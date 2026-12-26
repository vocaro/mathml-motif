// The JNI layer of the Android package: what `Native.kt` declares, on the core's C interface
// (src/capi/include/math_motif.h). scripts/build-android.sh compiles it with the NDK and links it
// with the core into libmath_motif.so.
//
// A parsed tree crosses in one array of bytes, and so does a layout: one call for a formula of any
// size. `Tree.kt` and `Drawing.kt` are the other ends, and say what the bytes are. Numbers are as the
// processor has them, which on every Android ABI is little-endian. A tree that an app builds crosses
// the other way an element at a time, into an `MMLTree` of the core's, which says of each element
// whether it has a use for it.
//
// Text is UTF-8 on the core's side and UTF-16 on Java's. JNI's own conversions read and write a
// variant of UTF-8 without characters past U+FFFF, which mathematics is full of, so the two here are
// this file's own.
//
// The core goes on with a stack of its own where a thread has little left (`limits::with_stack`), and
// may call back from there. ART refuses a call into Java from a stack it does not know as the
// thread's, so such a call is handed to a thread of this file's and waited for (`call_java`).

#include <jni.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "math_motif.h"

static JavaVM *machine;
static jclass native_class;
static jclass string_class;
static jmethodID failure_method;
static jmethodID face_for_method;
static jmethodID face_named_method;
static jmethodID ink_method;
static jmethodID compose_method;

JNIEXPORT jint JNICALL JNI_OnLoad(JavaVM *loaded, void *reserved) {
    (void)reserved;
    machine = loaded;
    JNIEnv *env;
    if ((*loaded)->GetEnv(loaded, (void **)&env, JNI_VERSION_1_6) != JNI_OK) return JNI_ERR;
    jclass native = (*env)->FindClass(env, "com/vocaro/mathmotif/Native");
    jclass string = (*env)->FindClass(env, "java/lang/String");
    if (!native || !string) return JNI_ERR;
    native_class = (*env)->NewGlobalRef(env, native);
    string_class = (*env)->NewGlobalRef(env, string);
    failure_method = (*env)->GetStaticMethodID(env, native, "failure", "(ILjava/lang/String;)Ljava/lang/Throwable;");
    face_for_method = (*env)->GetStaticMethodID(env, native, "faceFor", "(Ljava/lang/Object;I)J");
    face_named_method = (*env)->GetStaticMethodID(env, native, "faceNamed", "(Ljava/lang/Object;Ljava/lang/String;ZZ)J");
    ink_method = (*env)->GetStaticMethodID(env, native, "ink", "(Ljava/lang/Object;I)[F");
    compose_method = (*env)->GetStaticMethodID(env, native, "compose", "(Ljava/lang/Object;I[Ljava/lang/String;JZ)Ljava/lang/String;");
    if (!native_class || !string_class || !failure_method || !face_for_method || !face_named_method || !ink_method || !compose_method) return JNI_ERR;
    return JNI_VERSION_1_6;
}

// MARK: Calling Java

// Where the calling thread's own stack is: zero until `note_stack` has looked.
static __thread uintptr_t stack_low, stack_high;

// Finds the stack of the thread that calls. Every function Java calls begins with this, which is
// on that stack.
static void note_stack(void) {
    if (stack_high) return;
    pthread_attr_t attributes;
    void *base = NULL;
    size_t size = 0;
    if (pthread_getattr_np(pthread_self(), &attributes) == 0) {
        pthread_attr_getstack(&attributes, &base, &size);
        pthread_attr_destroy(&attributes);
    }
    // A stack that cannot be found is taken to be everywhere: its calls go straight to Java.
    stack_low = size ? (uintptr_t)base : 0;
    stack_high = size ? (uintptr_t)base + size : UINTPTR_MAX;
}

static JNIEnv *environment(void) {
    JNIEnv *env = NULL;
    jint status = (*machine)->GetEnv(machine, (void **)&env, JNI_VERSION_1_6);
    if (status == JNI_EDETACHED) status = (*machine)->AttachCurrentThreadAsDaemon(machine, &env, NULL);
    return status == JNI_OK ? env : NULL;
}

// Clears an exception that Java left, and says whether there was one: a callback must return.
static bool failed(JNIEnv *env) {
    if (!(*env)->ExceptionCheck(env)) return false;
    (*env)->ExceptionClear(env);
    return true;
}

typedef void (*JavaCall)(JNIEnv *env, void *argument);

typedef struct {
    JavaCall call;
    void *argument;
    bool is_done;
} Job;

// One caller at a time has the helper.
static pthread_mutex_t helper_turn = PTHREAD_MUTEX_INITIALIZER;
static pthread_mutex_t job_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t job_posted = PTHREAD_COND_INITIALIZER;
static pthread_cond_t job_done = PTHREAD_COND_INITIALIZER;
static Job *job;
static bool is_helper_started;

static void *help(void *unused) {
    (void)unused;
    JNIEnv *env = environment();
    pthread_mutex_lock(&job_lock);
    for (;;) {
        while (!job) pthread_cond_wait(&job_posted, &job_lock);
        Job *current = job;
        pthread_mutex_unlock(&job_lock);
        if (env) current->call(env, current->argument);
        pthread_mutex_lock(&job_lock);
        job = NULL;
        current->is_done = true;
        pthread_cond_broadcast(&job_done);
    }
    return NULL;
}

// Runs `call` where it may call Java: here, on the thread's own stack, and otherwise on the helper
// thread while this one waits. Where no thread can be had, `call` does not run, and `argument`
// keeps the answer it came with. A call that makes local references goes in a `Framed`.
static void call_java(JavaCall call, void *argument) {
    note_stack();
    uintptr_t here = (uintptr_t)__builtin_frame_address(0);
    if (here >= stack_low && here < stack_high) {
        JNIEnv *env = environment();
        if (env) call(env, argument);
        return;
    }
    pthread_mutex_lock(&helper_turn);
    pthread_mutex_lock(&job_lock);
    if (!is_helper_started) {
        pthread_t thread;
        is_helper_started = pthread_create(&thread, NULL, help, NULL) == 0;
        if (is_helper_started) pthread_detach(thread);
    }
    if (is_helper_started) {
        Job posted = {call, argument, false};
        job = &posted;
        pthread_cond_signal(&job_posted);
        while (!posted.is_done) pthread_cond_wait(&job_done, &job_lock);
    }
    pthread_mutex_unlock(&job_lock);
    pthread_mutex_unlock(&helper_turn);
}

// A call in a frame of local references of its own, which are freed when it returns: a layout makes
// such calls by the thousand.
typedef struct {
    JavaCall call;
    void *argument;
} Framed;

static void framed(JNIEnv *env, void *argument) {
    Framed *inner = argument;
    if ((*env)->PushLocalFrame(env, 16) != JNI_OK) {
        failed(env);
        return;
    }
    inner->call(env, inner->argument);
    (*env)->PopLocalFrame(env, NULL);
}

static void drop_reference(JNIEnv *env, void *reference) {
    (*env)->DeleteGlobalRef(env, reference);
}

// Gives up a global reference, from any thread and any stack.
static void release_reference(void *reference) {
    if (reference) call_java(drop_reference, reference);
}

// MARK: Text

// UTF-16 for `text`, in `units`, which has room for one unit for each of its bytes. What is not
// UTF-8 reads as U+FFFD. Returns how many units there are.
static jsize utf16(MMLString text, jchar *units) {
    const uint8_t *bytes = (const uint8_t *)text.data;
    size_t place = 0;
    jsize count = 0;
    while (place < text.length) {
        uint32_t character = bytes[place];
        size_t more;
        uint32_t least;
        if (character < 0x80) {
            units[count++] = (jchar)character;
            place++;
            continue;
        } else if (character >= 0xC2 && character < 0xE0) {
            more = 1, least = 0x80, character &= 0x1F;
        } else if (character >= 0xE0 && character < 0xF0) {
            more = 2, least = 0x800, character &= 0x0F;
        } else if (character >= 0xF0 && character < 0xF5) {
            more = 3, least = 0x10000, character &= 0x07;
        } else {
            units[count++] = 0xFFFD;
            place++;
            continue;
        }
        size_t read = 0;
        while (read < more && place + 1 + read < text.length && (bytes[place + 1 + read] & 0xC0) == 0x80) {
            character = character << 6 | (bytes[place + 1 + read] & 0x3F);
            read++;
        }
        if (read < more || character < least || character > 0x10FFFF || (character >= 0xD800 && character < 0xE000)) {
            units[count++] = 0xFFFD;
            place++;
        } else if (character < 0x10000) {
            units[count++] = (jchar)character;
            place += more + 1;
        } else {
            units[count++] = (jchar)(0xD800 + ((character - 0x10000) >> 10));
            units[count++] = (jchar)(0xDC00 + ((character - 0x10000) & 0x3FF));
            place += more + 1;
        }
    }
    return count;
}

// A Java string of `text`, or NULL when memory runs out.
static jstring string_from(JNIEnv *env, MMLString text) {
    jchar few[256];
    jchar *units = text.length <= 256 ? few : malloc(text.length * sizeof(jchar));
    if (!units) return NULL;
    jstring string = (*env)->NewString(env, units, utf16(text, units));
    if (units != few) free(units);
    return string;
}

// `string` as UTF-8, in memory at `*owned` for the caller to free. An unpaired surrogate becomes
// U+FFFD. Empty for NULL, and when memory runs out.
static MMLString utf8_from(JNIEnv *env, jstring string, char **owned) {
    *owned = NULL;
    MMLString none = {NULL, 0};
    if (!string) return none;
    jsize count = (*env)->GetStringLength(env, string);
    char *bytes = malloc((size_t)count * 3 + 1);
    if (!bytes) return none;
    const jchar *units = (*env)->GetStringCritical(env, string, NULL);
    if (!units) {
        free(bytes);
        return none;
    }
    size_t length = 0;
    for (jsize index = 0; index < count; index++) {
        uint32_t character = units[index];
        if (character >= 0xD800 && character < 0xDC00 && index + 1 < count && units[index + 1] >= 0xDC00 && units[index + 1] < 0xE000) {
            character = 0x10000 + ((character - 0xD800) << 10) + (units[++index] - 0xDC00);
        } else if (character >= 0xD800 && character < 0xE000) {
            character = 0xFFFD;
        }
        if (character < 0x80) {
            bytes[length++] = (char)character;
        } else if (character < 0x800) {
            bytes[length++] = (char)(0xC0 | character >> 6);
            bytes[length++] = (char)(0x80 | (character & 0x3F));
        } else if (character < 0x10000) {
            bytes[length++] = (char)(0xE0 | character >> 12);
            bytes[length++] = (char)(0x80 | (character >> 6 & 0x3F));
            bytes[length++] = (char)(0x80 | (character & 0x3F));
        } else {
            bytes[length++] = (char)(0xF0 | character >> 18);
            bytes[length++] = (char)(0x80 | (character >> 12 & 0x3F));
            bytes[length++] = (char)(0x80 | (character >> 6 & 0x3F));
            bytes[length++] = (char)(0x80 | (character & 0x3F));
        }
    }
    (*env)->ReleaseStringCritical(env, string, units);
    *owned = bytes;
    MMLString text = {bytes, length};
    return text;
}

static jobjectArray strings_of(JNIEnv *env, jsize count) {
    return (*env)->NewObjectArray(env, count, string_class, NULL);
}

// Throws what `Native.failure` makes of `status` and `detail`, and frees `detail`.
static void fail(JNIEnv *env, MMLStatus status, MMLText *detail) {
    jstring reason = string_from(env, mml_text_string(detail));
    mml_text_free(detail);
    if (failed(env)) reason = NULL;
    jthrowable failure = (*env)->CallStaticObjectMethod(env, native_class, failure_method, (jint)status, reason);
    if (failure && !(*env)->ExceptionCheck(env)) (*env)->Throw(env, failure);
}

// MARK: Bytes to Java

typedef struct {
    uint8_t *data;
    size_t length;
    size_t capacity;
    bool is_failed;
} Buffer;

static void put(Buffer *buffer, const void *bytes, size_t count) {
    if (buffer->is_failed) return;
    if (count > buffer->capacity - buffer->length) {
        size_t capacity = buffer->capacity ? buffer->capacity : 4096;
        while (capacity - buffer->length < count) {
            if (capacity > SIZE_MAX / 2) {
                buffer->is_failed = true;
                return;
            }
            capacity *= 2;
        }
        uint8_t *grown = realloc(buffer->data, capacity);
        if (!grown) {
            buffer->is_failed = true;
            return;
        }
        buffer->data = grown;
        buffer->capacity = capacity;
    }
    if (count) memcpy(buffer->data + buffer->length, bytes, count);
    buffer->length += count;
}

static void put_byte(Buffer *buffer, uint8_t value) {
    put(buffer, &value, 1);
}

static void put_int(Buffer *buffer, size_t value) {
    int32_t number = value > INT32_MAX ? INT32_MAX : (int32_t)value;
    if (value > INT32_MAX) buffer->is_failed = true;
    put(buffer, &number, sizeof number);
}

static void put_long(Buffer *buffer, int64_t value) {
    put(buffer, &value, sizeof value);
}

static void put_double(Buffer *buffer, double value) {
    put(buffer, &value, sizeof value);
}

static void put_string(Buffer *buffer, MMLString string) {
    put_int(buffer, string.length);
    put(buffer, string.data, string.length);
}

static void put_point(Buffer *buffer, MMLPoint point) {
    put_double(buffer, point.x);
    put_double(buffer, point.y);
}

static void put_rect(Buffer *buffer, MMLRect rect) {
    put_double(buffer, rect.x);
    put_double(buffer, rect.y);
    put_double(buffer, rect.width);
    put_double(buffer, rect.height);
}

// The buffer's bytes as a Java array, freeing the buffer. Throws `limitExceeded` for one that
// could not be written or is more than an array holds.
static jbyteArray array_from(JNIEnv *env, Buffer *buffer) {
    jbyteArray array = NULL;
    if (!buffer->is_failed && buffer->length <= INT32_MAX) {
        array = (*env)->NewByteArray(env, (jsize)buffer->length);
        if (array) (*env)->SetByteArrayRegion(env, array, 0, (jsize)buffer->length, (const jbyte *)buffer->data);
    } else {
        fail(env, MML_STATUS_LIMIT_EXCEEDED, NULL);
    }
    free(buffer->data);
    return array;
}

// MARK: Trees

// `string` as `utf8_from` gives it. Where memory runs out this throws an `OutOfMemoryError`, since a
// tree without some of its text is another formula. Returns whether it did not.
static bool tree_text(JNIEnv *env, jstring string, char **owned, MMLString *text) {
    *text = utf8_from(env, string, owned);
    if (!string || *owned) return true;
    if (!(*env)->ExceptionCheck(env)) {
        jclass error = (*env)->FindClass(env, "java/lang/OutOfMemoryError");
        if (error) (*env)->ThrowNew(env, error, "the text of a formula");
    }
    return false;
}

// An `MMLTree`, for `Tree.kt` to hand a tree of the app's over to.
JNIEXPORT jlong JNICALL Java_com_vocaro_mathmotif_Native_treeNew(JNIEnv *env, jclass type) {
    (void)env, (void)type;
    note_stack();
    return (jlong)(intptr_t)mml_tree_new();
}

JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_treeFree(JNIEnv *env, jclass type, jlong tree) {
    (void)env, (void)type;
    note_stack();
    mml_tree_free((MMLTree *)(intptr_t)tree);
}

// Offers the tree the next element, and returns whether it is now open: `mml_tree_open`.
JNIEXPORT jboolean JNICALL Java_com_vocaro_mathmotif_Native_treeOpen(JNIEnv *env, jclass type, jlong tree, jstring name) {
    (void)type;
    note_stack();
    char *owned;
    MMLString text;
    if (!tree_text(env, name, &owned, &text)) return JNI_FALSE;
    bool is_open = mml_tree_open((MMLTree *)(intptr_t)tree, text);
    free(owned);
    return is_open ? JNI_TRUE : JNI_FALSE;
}

// Gives the element that is open its attributes, a name and then its value for each, and its text.
JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_treeFill(JNIEnv *env, jclass type, jlong tree, jobjectArray attributes, jstring text) {
    (void)type;
    note_stack();
    MMLTree *open = (MMLTree *)(intptr_t)tree;
    jsize count = attributes ? (*env)->GetArrayLength(env, attributes) : 0;
    for (jsize index = 0; index + 1 < count; index += 2) {
        jstring name = (*env)->GetObjectArrayElement(env, attributes, index);
        jstring value = (*env)->GetObjectArrayElement(env, attributes, index + 1);
        char *owned_name = NULL, *owned_value = NULL;
        MMLString name_text, value_text;
        bool is_read = tree_text(env, name, &owned_name, &name_text) && tree_text(env, value, &owned_value, &value_text);
        if (is_read) mml_tree_set_attribute(open, name_text, value_text);
        free(owned_name);
        free(owned_value);
        if (!is_read) return;
        (*env)->DeleteLocalRef(env, name);
        (*env)->DeleteLocalRef(env, value);
    }
    char *owned;
    MMLString content;
    if (!tree_text(env, text, &owned, &content)) return;
    if (content.length) mml_tree_set_text(open, content);
    free(owned);
}

// Places the element that is open, an `malignmark`, in its token's text, in UTF-16 units.
JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_treeSetTokenTextOffset(JNIEnv *env, jclass type, jlong tree, jlong offset) {
    (void)env, (void)type;
    note_stack();
    mml_tree_set_token_text_offset_utf16((MMLTree *)(intptr_t)tree, offset);
}

JNIEXPORT jboolean JNICALL Java_com_vocaro_mathmotif_Native_treeWantsChild(JNIEnv *env, jclass type, jlong tree) {
    (void)env, (void)type;
    note_stack();
    return mml_tree_wants_child((MMLTree *)(intptr_t)tree) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_treeClose(JNIEnv *env, jclass type, jlong tree) {
    (void)env, (void)type;
    note_stack();
    mml_tree_close((MMLTree *)(intptr_t)tree);
}

JNIEXPORT jboolean JNICALL Java_com_vocaro_mathmotif_Native_treeIsWhole(JNIEnv *env, jclass type, jlong tree) {
    (void)env, (void)type;
    note_stack();
    return mml_tree_is_whole((const MMLTree *)(intptr_t)tree) ? JNI_TRUE : JNI_FALSE;
}

// The `src`s of the tree's `mglyph`s, each once, in the markup's order.
JNIEXPORT jobjectArray JNICALL Java_com_vocaro_mathmotif_Native_treeSources(JNIEnv *env, jclass type, jlong tree) {
    (void)type;
    note_stack();
    const MMLTree *made = (const MMLTree *)(intptr_t)tree;
    size_t count = mml_tree_source_count(made);
    if (count > INT32_MAX) count = 0;
    jobjectArray sources = strings_of(env, (jsize)count);
    for (size_t index = 0; sources && index < count; index++) {
        jstring source = string_from(env, mml_tree_source(made, index));
        if (!source) return NULL;
        (*env)->SetObjectArrayElement(env, sources, (jsize)index, source);
        (*env)->DeleteLocalRef(env, source);
    }
    return sources;
}

// What a parsed tree is in bytes, for `Tree.decode`: each element opens with its name, its
// attributes, its text and where it stands in its token's text, and closes after its children.
enum { TREE_OPEN = 1, TREE_CLOSE = 2 };

typedef struct {
    Buffer *buffer;
    int32_t count;
} Attributes;

static void put_attribute(void *context, MMLString name, MMLString value) {
    Attributes *attributes = context;
    put_string(attributes->buffer, name);
    put_string(attributes->buffer, value);
    attributes->count++;
}

// Writes an element, which stands at `offset` in its token's text, in UTF-16 units, or at none if
// that is negative. The parser bounds how deep its trees are.
static void put_tree(Buffer *buffer, const MMLNode *node, int64_t offset, int depth) {
    put_byte(buffer, TREE_OPEN);
    put_string(buffer, mml_node_name(node));
    size_t count_place = buffer->length;
    put_int(buffer, 0);
    Attributes attributes = {buffer, 0};
    mml_node_each_attribute(node, &attributes, put_attribute);
    if (!buffer->is_failed) memcpy(buffer->data + count_place, &attributes.count, sizeof attributes.count);
    put_string(buffer, mml_node_text(node));
    put_long(buffer, offset);
    size_t children = depth < MML_LIMIT_TREE_DEPTH ? mml_node_child_count(node) : 0;
    int64_t *offsets = children ? malloc(children * sizeof *offsets) : NULL;
    if (children && !offsets) buffer->is_failed = true;
    size_t placed = offsets ? mml_node_child_token_text_offsets_utf16(node, offsets, children) : 0;
    for (size_t index = 0; index < placed && !buffer->is_failed; index++) put_tree(buffer, mml_node_child(node, index), offsets[index], depth + 1);
    free(offsets);
    put_byte(buffer, TREE_CLOSE);
}

static jbyteArray parse_formula(JNIEnv *env, jbyteArray data, bool latex) {
    note_stack();
    jsize length = (*env)->GetArrayLength(env, data);
    jbyte *bytes = (*env)->GetByteArrayElements(env, data, NULL);
    if (!bytes) return NULL;
    MMLNode *node = NULL;
    MMLText *detail = NULL;
    MMLStatus status = latex ? mml_node_parse_latex((const uint8_t *)bytes, (size_t)length, &node, &detail)
        : mml_node_parse((const uint8_t *)bytes, (size_t)length, &node, &detail);
    (*env)->ReleaseByteArrayElements(env, data, bytes, JNI_ABORT);
    if (!node) {
        fail(env, status, detail);
        return NULL;
    }
    Buffer buffer = {NULL, 0, 0, false};
    put_tree(&buffer, node, -1, 0);
    mml_node_free(node);
    return array_from(env, &buffer);
}

JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_abiVersion(JNIEnv *env, jclass type) {
    (void)env;
    (void)type;
    return (jint)mml_abi_version();
}

// `Native.kt` tests these bits by number.
_Static_assert(MML_FEATURE_MATHML == 1 && MML_FEATURE_ENCODINGS == 4 && MML_FEATURE_NATIVE_XML == 16, "Native.kt has other bits");

JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_features(JNIEnv *env, jclass type) {
    (void)env;
    (void)type;
    return (jint)mml_features();
}

// The core's bounds on untrusted input that `MathLimits` has.
JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_limitDepth(JNIEnv *env, jclass type) {
    (void)env, (void)type;
    return MML_LIMIT_DEPTH;
}

JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_limitNodes(JNIEnv *env, jclass type) {
    (void)env, (void)type;
    return MML_LIMIT_NODES;
}

JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_limitMarkupBytes(JNIEnv *env, jclass type) {
    (void)env, (void)type;
    return MML_LIMIT_MARKUP_BYTES;
}

JNIEXPORT jbyteArray JNICALL Java_com_vocaro_mathmotif_Native_parse(JNIEnv *env, jclass type, jbyteArray data) {
    (void)type;
    return parse_formula(env, data, false);
}

JNIEXPORT jbyteArray JNICALL Java_com_vocaro_mathmotif_Native_parseLatex(JNIEnv *env, jclass type, jbyteArray data) {
    (void)type;
    return parse_formula(env, data, true);
}

#ifdef MML_BUILD_NATIVE_XML
// Internal entry point for the Android native XML build, from src/capi/src/android_xml.rs.
extern MMLStatus mml_markup_decode(const uint8_t *, size_t, MMLText **, MMLText **);

JNIEXPORT jstring JNICALL Java_com_vocaro_mathmotif_Native_decodeMarkup(JNIEnv *env, jclass type, jbyteArray data) {
    (void)type;
    jsize length = (*env)->GetArrayLength(env, data);
    jbyte *bytes = (*env)->GetByteArrayElements(env, data, NULL);
    if (!bytes) return NULL;
    MMLText *text = NULL;
    MMLText *detail = NULL;
    MMLStatus status = mml_markup_decode((const uint8_t *)bytes, (size_t)length, &text, &detail);
    (*env)->ReleaseByteArrayElements(env, data, bytes, JNI_ABORT);
    if (!text) {
        fail(env, status, detail);
        return NULL;
    }
    jstring result = string_from(env, mml_text_string(text));
    mml_text_free(text);
    return result;
}
#endif

// MARK: Fonts

// What a face keeps of Java's: the buffer its bytes are in, and what measures its glyphs.
typedef struct {
    jobject buffer;
    jobject measurer;
} FaceKeep;

static void drop_face_keep(JNIEnv *env, void *context) {
    FaceKeep *keep = context;
    if (keep->buffer) (*env)->DeleteGlobalRef(env, keep->buffer);
    if (keep->measurer) (*env)->DeleteGlobalRef(env, keep->measurer);
}

static void release_face_keep(void *context) {
    call_java(drop_face_keep, context);
    free(context);
}

typedef struct {
    jobject measurer;
    uint16_t glyph;
    MMLRect *ink;
    bool is_found;
} InkCall;

static void call_ink(JNIEnv *env, void *argument) {
    InkCall *call = argument;
    jfloatArray result = (*env)->CallStaticObjectMethod(env, native_class, ink_method, call->measurer, (jint)call->glyph);
    if (failed(env) || !result || (*env)->GetArrayLength(env, result) < 4) return;
    jfloat values[4];
    (*env)->GetFloatArrayRegion(env, result, 0, 4, values);
    call->ink->x = values[0];
    call->ink->y = values[1];
    call->ink->width = values[2];
    call->ink->height = values[3];
    call->is_found = true;
}

static bool measure_ink(void *context, uint16_t glyph, MMLRect *ink) {
    InkCall call = {((FaceKeep *)context)->measurer, glyph, ink, false};
    Framed framed_call = {call_ink, &call};
    call_java(framed, &framed_call);
    return call.is_found;
}

JNIEXPORT jint JNICALL Java_com_vocaro_mathmotif_Native_fontIndexNamed(JNIEnv *env, jclass type, jobject buffer, jstring name) {
    (void)type;
    note_stack();
    const uint8_t *bytes = buffer ? (*env)->GetDirectBufferAddress(env, buffer) : NULL;
    jlong length = bytes ? (*env)->GetDirectBufferCapacity(env, buffer) : 0;
    if (length <= 0) return -1;
    char *owned;
    int64_t index = mml_font_index_named(bytes, (size_t)length, utf8_from(env, name, &owned));
    free(owned);
    return index > INT32_MAX ? -1 : (jint)index;
}

// A face of the font in `buffer`, which is direct, with a reference for the caller to release.
// `measurer` is NULL for glyphs that the core measures by their outlines.
JNIEXPORT jlong JNICALL Java_com_vocaro_mathmotif_Native_faceNew(JNIEnv *env, jclass type, jobject buffer, jint index, jintArray tags,
                                                                   jdoubleArray values, jobject measurer) {
    (void)type;
    note_stack();
    const uint8_t *bytes = buffer ? (*env)->GetDirectBufferAddress(env, buffer) : NULL;
    jlong length = bytes ? (*env)->GetDirectBufferCapacity(env, buffer) : 0;
    if (length <= 0 || index < 0) return 0;

    enum { MOST = MML_LIMIT_VARIATIONS };
    jint axis_tags[MOST];
    jdouble axis_values[MOST];
    MMLVariation variations[MOST];
    jsize count = tags && values ? (*env)->GetArrayLength(env, tags) : 0;
    if (count > 0 && (*env)->GetArrayLength(env, values) < count) count = (*env)->GetArrayLength(env, values);
    if (count > MOST) count = MOST;
    if (count > 0) {
        (*env)->GetIntArrayRegion(env, tags, 0, count, axis_tags);
        (*env)->GetDoubleArrayRegion(env, values, 0, count, axis_values);
    }
    for (jsize axis = 0; axis < count; axis++) {
        variations[axis].tag = (uint32_t)axis_tags[axis];
        variations[axis].value = axis_values[axis];
    }

    FaceKeep *keep = calloc(1, sizeof *keep);
    if (!keep) return 0;
    keep->buffer = (*env)->NewGlobalRef(env, buffer);
    keep->measurer = measurer ? (*env)->NewGlobalRef(env, measurer) : NULL;
    if (!keep->buffer || (measurer && !keep->measurer)) {
        release_face_keep(keep);
        return 0;
    }
    MMLFontData data = {bytes, (size_t)length, release_face_keep, measurer ? measure_ink : NULL, keep, NULL};
    return (jlong)(intptr_t)mml_face_new(data, (uint32_t)index, variations, (size_t)count);
}

JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_faceRelease(JNIEnv *env, jclass type, jlong face) {
    (void)env, (void)type;
    note_stack();
    mml_face_release((const MMLFace *)(intptr_t)face);
}

typedef struct {
    jobject source;
    uint32_t character;
    MMLString name;
    bool is_bold;
    bool is_italic;
    const MMLFace *face;
} FaceCall;

static void call_face_for(JNIEnv *env, void *argument) {
    FaceCall *call = argument;
    jlong face = (*env)->CallStaticLongMethod(env, native_class, face_for_method, call->source, (jint)call->character);
    if (!failed(env)) call->face = (const MMLFace *)(intptr_t)face;
}

static void call_face_named(JNIEnv *env, void *argument) {
    FaceCall *call = argument;
    jstring name = string_from(env, call->name);
    if (failed(env) || !name) return;
    jlong face = (*env)->CallStaticLongMethod(env, native_class, face_named_method, call->source, name, (jboolean)call->is_bold,
                                              (jboolean)call->is_italic);
    if (!failed(env)) call->face = (const MMLFace *)(intptr_t)face;
}

// Java keeps its own reference to each face it answers with, so layout's is added here.
static const MMLFace *fallback_face_for(void *context, uint32_t character) {
    FaceCall call = {context, character, {NULL, 0}, false, false, NULL};
    Framed framed_call = {call_face_for, &call};
    call_java(framed, &framed_call);
    return mml_face_retain(call.face);
}

static const MMLFace *fallback_face_named(void *context, MMLString name, bool is_bold, bool is_italic) {
    FaceCall call = {context, 0, name, is_bold, is_italic, NULL};
    Framed framed_call = {call_face_named, &call};
    call_java(framed, &framed_call);
    return mml_face_retain(call.face);
}

// Fonts whose math font is `face`, which look past it by asking `fallback`: see `Native.faceFor`.
JNIEXPORT jlong JNICALL Java_com_vocaro_mathmotif_Native_fontsNew(JNIEnv *env, jclass type, jlong face, jobject fallback) {
    (void)type;
    note_stack();
    jobject source = (*env)->NewGlobalRef(env, fallback);
    if (!source) return 0;
    MMLFallback host = {source, fallback_face_for, fallback_face_named, release_reference};
    const MMLFace *faces[1] = {(const MMLFace *)(intptr_t)face};
    return (jlong)(intptr_t)mml_fonts_new(faces, 1, &host);
}

JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_fontsFree(JNIEnv *env, jclass type, jlong fonts) {
    (void)env, (void)type;
    note_stack();
    mml_fonts_free((MMLFonts *)(intptr_t)fonts);
}

// MARK: Layout

static void put_command(Buffer *buffer, const MMLCommand *command) {
    put_int(buffer, (size_t)command->kind);
    put_point(buffer, command->origin);
    put_double(buffer, command->color.red);
    put_double(buffer, command->color.green);
    put_double(buffer, command->color.blue);
    put_double(buffer, command->color.alpha);
    switch (command->kind) {
    case MML_COMMAND_KIND_GLYPHS: {
        const MMLGlyphs *run = &command->content.glyphs;
        put_int(buffer, run->face);
        put_double(buffer, run->size);
        put_int(buffer, run->is_reflected);
        put_double(buffer, run->reflection_width);
        put_double(buffer, run->transform.a);
        put_double(buffer, run->transform.b);
        put_double(buffer, run->transform.c);
        put_double(buffer, run->transform.d);
        put_double(buffer, run->transform.tx);
        put_double(buffer, run->transform.ty);
        put_rect(buffer, run->ink);
        put_int(buffer, run->count);
        for (size_t index = 0; index < run->count; index++) put_int(buffer, run->glyphs[index]);
        for (size_t index = 0; index < run->count; index++) put_point(buffer, run->positions[index]);
        break;
    }
    case MML_COMMAND_KIND_RECT:
        put_rect(buffer, command->content.rect);
        break;
    case MML_COMMAND_KIND_PATH: {
        const MMLPath *path = &command->content.path;
        put_int(buffer, path->is_filled);
        put_double(buffer, path->line_width);
        put_int(buffer, path->dash_count);
        for (size_t index = 0; index < path->dash_count; index++) put_double(buffer, path->dashes[index]);
        put_int(buffer, path->count);
        for (size_t index = 0; index < path->count; index++) {
            put_int(buffer, (size_t)path->elements[index].verb);
            for (int point = 0; point < 3; point++) put_point(buffer, path->elements[index].points[point]);
        }
        break;
    }
    case MML_COMMAND_KIND_IMAGE:
        put_string(buffer, command->content.image.source);
        put_rect(buffer, command->content.image.rect);
        break;
    }
}

// Writes a layout as `Drawing.kt` reads one: its size, its faces as the core has them, then each
// row with what to draw for it and where it draws its marked elements.
static void put_layout(Buffer *buffer, const MMLLayout *layout) {
    MMLMetrics metrics = mml_layout_metrics(layout);
    put_double(buffer, metrics.width);
    put_double(buffer, metrics.ascent);
    put_double(buffer, metrics.descent);
    put_double(buffer, metrics.axis_height);
    put_double(buffer, metrics.widest_unbreakable_width);
    size_t faces = mml_layout_face_count(layout);
    put_int(buffer, faces);
    for (size_t index = 0; index < faces; index++) put_long(buffer, (int64_t)(intptr_t)mml_layout_face(layout, index));
    size_t rows = mml_layout_row_count(layout);
    put_int(buffer, rows);
    for (size_t index = 0; index < rows; index++) {
        MMLRow row = mml_layout_row(layout, index);
        put_point(buffer, row.origin);
        put_double(buffer, row.width);
        put_double(buffer, row.ascent);
        put_double(buffer, row.descent);
        size_t count = 0;
        const MMLCommand *commands = mml_layout_commands(layout, index, &count);
        put_int(buffer, count);
        for (size_t command = 0; command < count; command++) put_command(buffer, &commands[command]);
        const MMLElement *elements = mml_layout_elements(layout, index, &count);
        put_int(buffer, count);
        for (size_t element = 0; element < count; element++) {
            put_string(buffer, elements[element].id);
            put_string(buffer, elements[element].href);
            put_rect(buffer, elements[element].frame);
        }
    }
}

// Lays the `MMLTree` at `tree` out. `sources` names the images that `mglyph`s have, and `images` has five
// numbers for each: its width, its height, an `MMLStretch`, and its italic correction and its
// accent's place, NaN for none. `color` is Android's: alpha, red, green and blue, a byte each.
JNIEXPORT jbyteArray JNICALL Java_com_vocaro_mathmotif_Native_layout(JNIEnv *env, jclass type, jlong tree, jlong fonts, jdouble font_size,
                                                                       jint color, jboolean is_display, jboolean has_script_forms,
                                                                       jdouble device_scale, jobjectArray sources, jdoubleArray images,
                                                                       jdouble maximum_width, jdouble first_row_maximum_width) {
    (void)type;
    note_stack();
    enum { NUMBERS = 5 };
    jsize image_count = sources ? (*env)->GetArrayLength(env, sources) : 0;
    if (!images || (*env)->GetArrayLength(env, images) < image_count * NUMBERS) image_count = 0;
    MMLImage *placed = image_count ? calloc((size_t)image_count, sizeof *placed) : NULL;
    char **names = image_count ? calloc((size_t)image_count, sizeof *names) : NULL;
    const MMLNode *node = mml_tree_node((const MMLTree *)(intptr_t)tree);
    if (!node || (image_count && (!placed || !names))) {
        free(placed);
        free(names);
        fail(env, MML_STATUS_LIMIT_EXCEEDED, NULL);
        return NULL;
    }
    for (jsize index = 0; index < image_count; index++) {
        jdouble numbers[NUMBERS];
        (*env)->GetDoubleArrayRegion(env, images, index * NUMBERS, NUMBERS, numbers);
        jstring source = (*env)->GetObjectArrayElement(env, sources, index);
        placed[index] = mml_image(utf8_from(env, source, &names[index]), numbers[0], numbers[1]);
        (*env)->DeleteLocalRef(env, source);
        placed[index].stretch = (uint32_t)numbers[2];
        placed[index].italic_correction = numbers[3];
        placed[index].top_accent_attachment = numbers[4];
    }

    MMLStyle style = mml_style(font_size);
    uint32_t argb = (uint32_t)color;
    style.color.alpha = (argb >> 24) / 255.0;
    style.color.red = (argb >> 16 & 0xFF) / 255.0;
    style.color.green = (argb >> 8 & 0xFF) / 255.0;
    style.color.blue = (argb & 0xFF) / 255.0;
    style.display = is_display;
    style.script_forms = has_script_forms;
    style.device_scale = device_scale;
    style.images = placed;
    style.image_count = (size_t)image_count;

    MMLLayout *layout = NULL;
    MMLText *detail = NULL;
    MMLStatus status = mml_layout_new(node, (const MMLFonts *)(intptr_t)fonts, &style, maximum_width, first_row_maximum_width, &layout, &detail);
    for (jsize index = 0; index < image_count; index++) free(names[index]);
    free(names);
    free(placed);
    if (!layout) {
        fail(env, status, detail);
        return NULL;
    }
    Buffer buffer = {NULL, 0, 0, false};
    put_layout(&buffer, layout);
    mml_layout_free(layout);
    return array_from(env, &buffer);
}

// MARK: Speech

typedef struct {
    jobject vocabulary;
    MMLPhrase phrase;
    const MMLString *parts;
    size_t part_count;
    int64_t number;
    bool flag;
    MMLText *result;
} ComposeCall;

static void call_compose(JNIEnv *env, void *argument) {
    ComposeCall *call = argument;
    if (call->part_count > INT32_MAX) return;
    jobjectArray parts = (*env)->NewObjectArray(env, (jsize)call->part_count, string_class, NULL);
    if (failed(env) || !parts) return;
    for (size_t index = 0; index < call->part_count; index++) {
        jstring part = string_from(env, call->parts[index]);
        if (failed(env) || !part) return;
        (*env)->SetObjectArrayElement(env, parts, (jsize)index, part);
        (*env)->DeleteLocalRef(env, part);
    }
    jstring phrase = (*env)->CallStaticObjectMethod(env, native_class, compose_method, call->vocabulary, (jint)call->phrase, parts,
                                                    (jlong)call->number, (jboolean)call->flag);
    if (failed(env) || !phrase) return;
    char *owned;
    mml_text_append(call->result, utf8_from(env, phrase, &owned));
    free(owned);
}

static void compose(void *context, MMLPhrase phrase, const MMLString *parts, size_t part_count, int64_t number, bool flag, MMLText *result) {
    ComposeCall call = {context, phrase, parts, part_count, number, flag, result};
    Framed framed_call = {call_compose, &call};
    call_java(framed, &framed_call);
}

// A catalog of the host's `vocabularies`, each called through `Native.compose`. `languages` has
// each one's tag, `words` its `MML_WORD_COUNT` words after the one before's, `accents_before` its
// accents that are said first, and `ordinals` its indices and their names in turn. Zero when
// something is missing.
JNIEXPORT jlong JNICALL Java_com_vocaro_mathmotif_Native_catalogNew(JNIEnv *env, jclass type, jobjectArray vocabularies, jobjectArray languages,
                                                                      jobjectArray words, jintArray accents_before, jobjectArray ordinals) {
    (void)type;
    note_stack();
    jsize count = (*env)->GetArrayLength(env, vocabularies);
    if (count <= 0 || (*env)->GetArrayLength(env, languages) < count || (*env)->GetArrayLength(env, words) < count * MML_WORD_COUNT ||
        (*env)->GetArrayLength(env, accents_before) < count || (*env)->GetArrayLength(env, ordinals) < count) {
        return 0;
    }
    // Every string, for the time of the call: the core copies them.
    size_t strings = (size_t)count * (1 + MML_WORD_COUNT);
    for (jsize index = 0; index < count; index++) {
        jobjectArray pairs = (*env)->GetObjectArrayElement(env, ordinals, index);
        strings += pairs ? (size_t)(*env)->GetArrayLength(env, pairs) : 0;
        (*env)->DeleteLocalRef(env, pairs);
    }
    char **owned = calloc(strings, sizeof *owned);
    MMLString *texts = calloc(strings, sizeof *texts);
    MMLOrdinal *names = calloc(strings, sizeof *names);
    MMLVocabulary *made = calloc((size_t)count, sizeof *made);
    jint *before = calloc((size_t)count, sizeof *before);
    MMLCatalog *catalog = NULL;
    if (owned && texts && names && made && before) {
        (*env)->GetIntArrayRegion(env, accents_before, 0, count, before);
        size_t next = 0, next_name = 0;
        for (jsize index = 0; index < count; index++) {
            jstring language = (*env)->GetObjectArrayElement(env, languages, index);
            made[index].language = utf8_from(env, language, &owned[next]);
            (*env)->DeleteLocalRef(env, language);
            next++;
            made[index].words = &texts[next];
            for (jsize word = 0; word < MML_WORD_COUNT; word++, next++) {
                jstring text = (*env)->GetObjectArrayElement(env, words, index * MML_WORD_COUNT + word);
                texts[next] = utf8_from(env, text, &owned[next]);
                (*env)->DeleteLocalRef(env, text);
            }
            made[index].accents_before = (uint32_t)before[index];
            jobjectArray pairs = (*env)->GetObjectArrayElement(env, ordinals, index);
            jsize pair_count = pairs ? (*env)->GetArrayLength(env, pairs) / 2 : 0;
            made[index].ordinals = &names[next_name];
            made[index].ordinal_count = (size_t)pair_count;
            for (jsize pair = 0; pair < pair_count; pair++, next_name++) {
                jstring ordinal_index = (*env)->GetObjectArrayElement(env, pairs, 2 * pair);
                jstring ordinal_name = (*env)->GetObjectArrayElement(env, pairs, 2 * pair + 1);
                names[next_name].index = utf8_from(env, ordinal_index, &owned[next++]);
                names[next_name].name = utf8_from(env, ordinal_name, &owned[next++]);
                (*env)->DeleteLocalRef(env, ordinal_index);
                (*env)->DeleteLocalRef(env, ordinal_name);
            }
            (*env)->DeleteLocalRef(env, pairs);
            jobject vocabulary = (*env)->GetObjectArrayElement(env, vocabularies, index);
            made[index].context = vocabulary ? (*env)->NewGlobalRef(env, vocabulary) : NULL;
            (*env)->DeleteLocalRef(env, vocabulary);
            // Without its object a vocabulary has no `compose`, and the core leaves it out.
            made[index].compose = made[index].context ? compose : NULL;
            made[index].release = release_reference;
        }
        catalog = mml_catalog_new(made, (size_t)count);
    }
    for (size_t index = 0; owned && index < strings; index++) free(owned[index]);
    free(owned);
    free(texts);
    free(names);
    free(made);
    free(before);
    return (jlong)(intptr_t)catalog;
}

JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_catalogFree(JNIEnv *env, jclass type, jlong catalog) {
    (void)env, (void)type;
    note_stack();
    mml_catalog_free((MMLCatalog *)(intptr_t)catalog);
}

JNIEXPORT jobjectArray JNICALL Java_com_vocaro_mathmotif_Native_builtinVocabulary(JNIEnv *env, jclass type, jstring language) {
    (void)type;
    note_stack();
    char *owned;
    MMLString tag = utf8_from(env, language, &owned);
    MMLString words[MML_WORD_COUNT];
    uint32_t before = 0;
    if (!mml_builtin_words(tag, words, &before)) {
        free(owned);
        return NULL;
    }
    size_t ordinals = 0;
    while (mml_builtin_ordinal(tag, ordinals).index.length) ordinals++;
    jobjectArray result = strings_of(env, MML_WORD_COUNT + 1 + (jsize)(2 * ordinals));
    char mask[16];
    snprintf(mask, sizeof mask, "%u", before);
    for (size_t index = 0; result && index < MML_WORD_COUNT + 1 + 2 * ordinals; index++) {
        MMLString value;
        if (index < MML_WORD_COUNT) value = words[index];
        else if (index == MML_WORD_COUNT) value = (MMLString){mask, strlen(mask)};
        else {
            size_t item = index - MML_WORD_COUNT - 1;
            MMLOrdinal ordinal = mml_builtin_ordinal(tag, item / 2);
            value = item % 2 ? ordinal.name : ordinal.index;
        }
        jstring text = string_from(env, value);
        if (!text) { result = NULL; break; }
        (*env)->SetObjectArrayElement(env, result, (jsize)index, text);
        (*env)->DeleteLocalRef(env, text);
    }
    free(owned);
    return result;
}

JNIEXPORT jstring JNICALL Java_com_vocaro_mathmotif_Native_builtinCompose(JNIEnv *env, jclass type, jstring language, jint phrase,
                                                                        jobjectArray parts, jlong number, jboolean flag) {
    (void)type;
    note_stack();
    jsize count = (*env)->GetArrayLength(env, parts);
    char *owned_tag;
    MMLString tag = utf8_from(env, language, &owned_tag);
    MMLString *texts = calloc((size_t)count + 1, sizeof *texts);
    char **owned = calloc((size_t)count + 1, sizeof *owned);
    MMLText *composed = NULL;
    if (texts && owned && phrase >= MML_PHRASE_JOIN && phrase <= MML_PHRASE_RESULT) {
        for (jsize index = 0; index < count; index++) {
            jstring text = (*env)->GetObjectArrayElement(env, parts, index);
            texts[index] = utf8_from(env, text, &owned[index]);
            (*env)->DeleteLocalRef(env, text);
        }
        composed = mml_builtin_compose(tag, (uint32_t)phrase, texts, (size_t)count, number, flag);
    }
    jstring result = string_from(env, mml_text_string(composed));
    mml_text_free(composed);
    for (jsize index = 0; owned && index < count; index++) free(owned[index]);
    free(texts);
    free(owned);
    free(owned_tag);
    return result;
}

// The tags of a catalog's vocabularies, the host's first; zero is the built-in ones.
JNIEXPORT jobjectArray JNICALL Java_com_vocaro_mathmotif_Native_languages(JNIEnv *env, jclass type, jlong catalog) {
    (void)type;
    note_stack();
    const MMLCatalog *known = (const MMLCatalog *)(intptr_t)catalog;
    size_t count = mml_catalog_language_count(known);
    if (count > INT32_MAX) count = 0;
    jobjectArray tags = strings_of(env, (jsize)count);
    for (size_t index = 0; tags && index < count; index++) {
        jstring tag = string_from(env, mml_catalog_language(known, index));
        if (!tag) return NULL;
        (*env)->SetObjectArrayElement(env, tags, (jsize)index, tag);
        (*env)->DeleteLocalRef(env, tag);
    }
    return tags;
}

// Reads the `MMLTree` at `tree` aloud: the reading, then the tag of the vocabulary it is in.
JNIEXPORT jobjectArray JNICALL Java_com_vocaro_mathmotif_Native_read(JNIEnv *env, jclass type, jlong tree, jstring locale, jlong catalog) {
    (void)type;
    note_stack();
    const MMLNode *node = mml_tree_node((const MMLTree *)(intptr_t)tree);
    char *owned;
    MMLString tag = utf8_from(env, locale, &owned);
    MMLText *language = NULL;
    MMLText *text = mml_node_read(node, tag, (const MMLCatalog *)(intptr_t)catalog, &language);
    free(owned);
    jobjectArray reading = strings_of(env, 2);
    jstring said = reading ? string_from(env, mml_text_string(text)) : NULL;
    jstring spoken = said ? string_from(env, mml_text_string(language)) : NULL;
    mml_text_free(text);
    mml_text_free(language);
    if (!spoken) return NULL;
    (*env)->SetObjectArrayElement(env, reading, 0, said);
    (*env)->SetObjectArrayElement(env, reading, 1, spoken);
    return reading;
}
