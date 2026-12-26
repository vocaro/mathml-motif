package com.vocaro.mathmotif

import java.lang.ref.PhantomReference
import java.lang.ref.ReferenceQueue
import java.nio.ByteBuffer

/**
 * The Rust core that does the package's work, through the JNI layer in `src/main/jni`, which says what
 * each function takes and gives. A pointer of the core's is a `Long`, zero for none.
 */
internal object Native {
    /** The version of the core's C interface that this package is written for: the header's `MML_ABI_VERSION`. */
    const val INTERFACE_VERSION = 3

    /** What the loaded library was built with, as `MMLFeature`s. */
    private val features: Int

    init {
        System.loadLibrary("math_motif")
        // An error, as for a library that does not load: no formula can be read, laid out or spoken.
        mismatch(abiVersion())?.let { throw UnsatisfiedLinkError(it) }
        features = features()
    }

    /** Why this package cannot use a library with `version` of the interface, or null when it can. */
    fun mismatch(version: Int): String? = if (version == INTERFACE_VERSION) null else
        "libmath_motif.so has version $version of its C interface, and this package needs version $INTERFACE_VERSION. " +
            "Package the library that scripts/build-android.sh builds from the same sources."

    /** Whether the core's own parser reads MathML: `MML_FEATURE_MATHML`. */
    val hasMathMLParser: Boolean get() = features and 1 != 0

    /** Whether the core decodes legacy encodings: `MML_FEATURE_ENCODINGS`. */
    val hasEncodings: Boolean get() = features and 4 != 0

    /** Whether Android's parser reads MathML, on what [decodeMarkup] gives: `MML_FEATURE_NATIVE_XML`. */
    val hasPlatformParser: Boolean get() = features and 16 != 0

    @JvmStatic external fun abiVersion(): Int
    @JvmStatic external fun features(): Int

    /** The header's `MML_LIMIT_DEPTH`, `MML_LIMIT_NODES` and `MML_LIMIT_MARKUP_BYTES`, for [MathLimits]. */
    @JvmStatic external fun limitDepth(): Int
    @JvmStatic external fun limitNodes(): Int
    @JvmStatic external fun limitMarkupBytes(): Int

    /** The parsed tree as [Tree.decode] reads it. Throws a [MathLayoutException]. */
    @JvmStatic external fun parse(data: ByteArray): ByteArray
    @JvmStatic external fun parseLatex(data: ByteArray): ByteArray

    /** An `MMLTree` of the core's, which [Tree.handed] fills and frees. */
    @JvmStatic external fun treeNew(): Long
    @JvmStatic external fun treeFree(tree: Long)

    /** Offers the tree the next element in document order. False when the tree needs no more of it. */
    @JvmStatic external fun treeOpen(tree: Long, name: String): Boolean

    /** Gives the element that is open its attributes, a name and then its value for each, and its text. */
    @JvmStatic external fun treeFill(tree: Long, attributes: Array<String>, text: String)

    /** Places the element that is open, an `malignmark`, in its token's text, in UTF-16 units. */
    @JvmStatic external fun treeSetTokenTextOffset(tree: Long, offset: Long)

    /** Whether the element that is open takes another child. */
    @JvmStatic external fun treeWantsChild(tree: Long): Boolean
    @JvmStatic external fun treeClose(tree: Long)

    /** False for a tree that is past the bounds on what is handed over, which is not laid out. */
    @JvmStatic external fun treeIsWhole(tree: Long): Boolean

    /** The `src`s of the tree's `mglyph`s, each once, in the markup's order. */
    @JvmStatic external fun treeSources(tree: Long): Array<String>?

    /** Shared bounded byte decoding for the SDK XML parser. Only a library with [hasPlatformParser] has it. */
    @JvmStatic external fun decodeMarkup(data: ByteArray): String

    /** Which face of the font file in `buffer` has this PostScript name, or -1. */
    @JvmStatic external fun fontIndexNamed(buffer: ByteBuffer, name: String): Int

    @JvmStatic external fun faceNew(buffer: ByteBuffer, index: Int, tags: IntArray, values: DoubleArray, measurer: Any?): Long

    @JvmStatic external fun faceRelease(face: Long)

    @JvmStatic external fun fontsNew(face: Long, fallback: Any): Long

    @JvmStatic external fun fontsFree(fonts: Long)

    /** The layout as [Drawing] reads it. Throws a [MathLayoutException]. */
    @JvmStatic external fun layout(
        tree: Long, fonts: Long, fontSize: Double, color: Int, isDisplay: Boolean, hasScriptForms: Boolean, deviceScale: Double,
        sources: Array<String>, images: DoubleArray, maximumWidth: Double, firstRowMaximumWidth: Double,
    ): ByteArray

    @JvmStatic external fun catalogNew(
        vocabularies: Array<Any>, languages: Array<String>, words: Array<String>, accentsBefore: IntArray, ordinals: Array<Array<String>>,
    ): Long

    @JvmStatic external fun builtinVocabulary(language: String): Array<String>?
    @JvmStatic external fun builtinCompose(language: String, phrase: Int, parts: Array<String>, number: Long, flag: Boolean): String

    @JvmStatic external fun catalogFree(catalog: Long)

    @JvmStatic external fun languages(catalog: Long): Array<String>?

    /** The reading, then the tag of the vocabulary it is in. */
    @JvmStatic external fun read(tree: Long, locale: String, catalog: Long): Array<String>?

    // What the JNI layer calls. Any thread may, and several at once.

    /** The exception for an `MMLStatus`. */
    @JvmStatic
    fun failure(status: Int, detail: String?): Throwable = when (status) {
        1 -> MathLayoutException.Unsupported(detail ?: "")
        2 -> MathLayoutException.LimitExceeded()
        3 -> MathLayoutException.InvalidMarkup(detail ?: "")
        else -> MathLayoutException.InvalidMarkup("internal error")
    }

    @JvmStatic
    fun faceFor(source: Any, character: Int): Long = (source as FontLibrary).faceFor(character)

    @JvmStatic
    fun faceNamed(source: Any, name: String, isBold: Boolean, isItalic: Boolean): Long = (source as FontLibrary).faceNamed(name, isBold, isItalic)

    @JvmStatic
    fun ink(measurer: Any, glyph: Int): FloatArray? = (measurer as InkMeasurer).ink(glyph)

    @JvmStatic
    fun compose(vocabulary: Any, phrase: Int, parts: Array<String>, number: Long, flag: Boolean): String {
        val phrases = MathPhrase.entries
        return (vocabulary as MathVocabulary).compose(phrases[phrase.coerceIn(0, phrases.size - 1)], parts.asList(), number, flag)
    }

    /**
     * Frees what the core made for `owner` once nothing refers to `owner` any more. `free` must not refer
     * to it. Nothing here has a thread: what is owed is freed when the next owner comes.
     */
    fun own(owner: Any, free: () -> Unit) {
        synchronized(owed) {
            while (true) {
                val gone = queue.poll() as Owed? ?: break
                owed.remove(gone)
                gone.free()
            }
            owed.add(Owed(owner, free))
        }
    }

    private class Owed(owner: Any, val free: () -> Unit) : PhantomReference<Any>(owner, queue)

    private val queue = ReferenceQueue<Any>()
    private val owed = HashSet<Owed>()
}
