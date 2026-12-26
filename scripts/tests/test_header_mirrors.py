"""The bindings' hand-written copies of the C interface agree with the headers.

C#, Kotlin and Swift each repeat part of what `math_motif.h` and `math_motif_windows.h` declare, and
no compiler sees both sides. This reads both as text and compares them. A copy that has fallen behind
corrupts memory or reads the wrong word, so whatever the patterns here do not understand is a
failure that names the file and the line, never something to pass over.

The first half is the readers and the comparisons, the second their tests on small invented sources
and then the repository's own files.
"""
from dataclasses import dataclass, field
from pathlib import Path
import re
import unittest

ROOT = Path(__file__).resolve().parents[2]
CORE_HEADER = "src/capi/include/math_motif.h"
WINDOWS_HEADER = "src/bindings/windows/native/include/math_motif_windows.h"
DOTNET = "src/bindings/windows/dotnet/MathMotif"
ANDROID = "src/bindings/android/src"
KOTLIN = f"{ANDROID}/main/kotlin/com/vocaro/mathmotif"
JNI = f"{ANDROID}/main/jni/math_motif_jni.c"
SWIFT = "src/bindings/apple/Sources/MathMotif"

# What each C type is in `Native.cs`. A pointer adds a `*` and drops `const`; a function pointer is a
# `delegate* unmanaged<parameters, result>`; a struct keeps its name. An enum that `Native.cs` declares
# keeps its name and any other is an `int`. A pointer to a struct that `Native.cs` does not declare is
# a pointer to `void`.
CSHARP_TYPES = {
    "void": "void", "bool": "byte", "char": "byte", "size_t": "nuint", "float": "float", "double": "double",
    "int8_t": "sbyte", "int16_t": "short", "int32_t": "int", "int64_t": "long",
    "uint8_t": "byte", "uint16_t": "ushort", "uint32_t": "uint", "uint64_t": "ulong",
}

# What each Kotlin type of an `external` function is in C. An `Array` of anything is a `jobjectArray`,
# and `?` changes nothing.
JNI_TYPES = {
    "Unit": "void", "Boolean": "jboolean", "Byte": "jbyte", "Char": "jchar", "Short": "jshort", "Int": "jint",
    "Long": "jlong", "Float": "jfloat", "Double": "jdouble", "String": "jstring", "Any": "jobject", "ByteBuffer": "jobject",
    "BooleanArray": "jbooleanArray", "ByteArray": "jbyteArray", "CharArray": "jcharArray", "ShortArray": "jshortArray",
    "IntArray": "jintArray", "LongArray": "jlongArray", "FloatArray": "jfloatArray", "DoubleArray": "jdoubleArray",
}

# The functions of the headers that `Native.cs` does not import, because the C# library has no use
# for them. One that it does import is compared all the same.
NOT_IN_CSHARP = {
    "mml_string",  # `Arena` and `Scratch` measure their own strings.
    # C# gets its faces and fallback from `mmlw_fonts_new`, and never looks inside a face.
    "mml_font_index_named", "mml_face_retain", "mml_face_data", "mml_face_index", "mml_face_variation_count", "mml_face_variation",
    "mml_fonts_new_with_system_fallback",
    # `mmlw_layout_draw_row` and `mmlw_layout_render` draw, so C# reads no commands.
    "mml_layout_commands", "mml_layout_face_count", "mml_layout_face",
    # C# asks a library for the number of its interface, and for nothing else about it.
    "mml_version", "mml_features",
    # C# builds its tree node by node, with offsets in bytes.
    "mml_tree_new", "mml_tree_free", "mml_tree_open", "mml_tree_set_attribute", "mml_tree_set_text", "mml_tree_set_token_text_offset",
    "mml_tree_set_token_text_offset_utf16", "mml_tree_wants_child", "mml_tree_close", "mml_tree_node", "mml_tree_is_whole",
    "mml_tree_source_count", "mml_tree_source", "mml_node_token_text_offset_utf16",
}

# Each number that a header defines, and where a binding states it again: the file, and the text that
# the number follows there. C and C++ read the header, and state nothing.
NUMBER_COPIES = {
    "MML_ABI_VERSION": (
        (f"{SWIFT}/RustCore/RustCore.swift", "static let interfaceVersion: UInt32 = "),
        (f"{KOTLIN}/Native.kt", "const val INTERFACE_VERSION = "),
        (f"{DOTNET}/Native.cs", "private const uint InterfaceVersion = "),
    ),
    # The bounds on untrusted input.
    "MML_LIMIT_DEPTH": (), "MML_LIMIT_NODES": (), "MML_LIMIT_TEXT_LENGTH": (), "MML_LIMIT_TABLE_WORK": (), "MML_LIMIT_TEXT_WORK": (),
    "MML_LIMIT_EXTENT": (), "MML_LIMIT_MARKUP_BYTES": (), "MML_LIMIT_VARIATIONS": (),
    "MML_LIMIT_TREE_DEPTH": (), "MML_LIMIT_TREE_NODES": (), "MML_LIMIT_TREE_BYTES": (),
}

# The enumerators that a binding with bare numbers leaves to its `else`, or `_`, on purpose.
KOTLIN_STATUS_ELSE = {"OK", "INVALID_ARGUMENT", "INTERNAL"}  # Never a failure, or a defect: "internal error".
KOTLIN_COMMAND_ELSE = {"IMAGE"}
KOTLIN_VERB_ELSE = {"CLOSE"}
STRETCH_ELSE = {"NONE"}

# The words whose names in Swift are not those in `MMLWord`.
SWIFT_LOCATIONS = {"w": "WEST", "nw": "NORTH_WEST", "n": "NORTH", "ne": "NORTH_EAST", "e": "EAST",
                   "se": "SOUTH_EAST", "s": "SOUTH", "sw": "SOUTH_WEST"}
SWIFT_STRIKES = {"updiagonalstrike": "UPWARD_DIAGONAL", "downdiagonalstrike": "DOWNWARD_DIAGONAL",
                 "verticalstrike": "VERTICAL", "horizontalstrike": "HORIZONTAL"}


class NotUnderstood(AssertionError):
    """A source has something that the patterns here do not cover."""


def screaming(name):
    """`doubleDot` as `DOUBLE_DOT`."""
    return re.sub(r"(?<!^)([A-Z])", r"_\1", name).upper()


def pascal(name):
    """`font_size` or `FONT_SIZE` as `FontSize`."""
    return "".join(part.capitalize() for part in name.split("_"))


def camel(name):
    """`font_size` or `FONT_SIZE` as `fontSize`."""
    return name[:1].lower() + pascal(name)[1:]


# Reading


@dataclass
class Token:
    text: str
    line: int


TOKEN = re.compile(r"""
    (?P<skip>\s+|//[^\n]*|/\*.*?\*/)
    |(?P<token>
        "(?:\\.|[^"\\\n])*" | '(?:\\[^\n']*|\\'|[^'\\\n])'
        | [A-Za-z_]\w* | \d\w*(?:\.\d\w*)? | -> | => | == | \?\? | (?!["'\#]|/\*)[^\w\s]
    )
    |(?P<directive>\#(?:\\\n|[^\n])*)
""", re.VERBOSE | re.DOTALL)


class Reader:
    """A source's tokens, without comments, and a place among them."""

    def __init__(self, file, text):
        self.file, self.tokens, self.index = file, [], 0
        position, line = 0, 1
        while position < len(text):
            match = TOKEN.match(text, position)
            if match and match["directive"] and text[text.rfind("\n", 0, position) + 1:position].strip():
                match = None
            if not match:
                raise NotUnderstood(f"{file}:{line}: cannot read {text[position:position + 20]!r}")
            if not match["skip"]:
                self.tokens.append(Token(match[0], line))
            line += match[0].count("\n")
            position = match.end()
        self.end = Token("the end of the file", line)

    @property
    def token(self):
        return self.tokens[self.index] if self.index < len(self.tokens) else self.end

    @property
    def line(self):
        return self.token.line

    @property
    def done(self):
        return self.index >= len(self.tokens)

    def fail(self, wanted):
        raise NotUnderstood(f"{self.file}:{self.line}: expected {wanted}, found `{self.token.text}`. Teach "
                            f"scripts/tests/test_header_mirrors.py to read this, or write it as the rest of the file does.")

    def next(self):
        token = self.token
        self.index += 1
        return token.text

    def accept(self, *texts):
        """Whether the next token is one of these, and past it if so."""
        if self.done or self.token.text not in texts:
            return False
        self.index += 1
        return True

    def take(self, words):
        """Past these tokens, given with spaces between."""
        for word in words.split():
            if not self.accept(word):
                self.fail(f"`{word}`")

    def name(self):
        if self.done or not re.fullmatch(r"[A-Za-z_]\w*", self.token.text):
            self.fail("a name")
        return self.next()

    def number(self):
        text = self.token.text
        if not re.fullmatch(r"\d+(\.0)?[uUlLfF]*", text):
            self.fail("a whole number")
        self.index += 1
        return int(float(text.rstrip("uUlLfF")))

    def places(self, words):
        """Where these tokens stand in a row."""
        words = words.split()
        texts = [token.text for token in self.tokens]
        return [index for index in range(len(texts)) if texts[index:index + len(words)] == words]

    def past(self, words):
        """Goes past the one place that has these tokens."""
        places = self.places(words)
        if len(places) != 1:
            raise NotUnderstood(f"{self.file}: expected `{words}` once, found it {len(places)} times")
        self.index = places[0] + len(words.split())

    def before(self, words):
        """Whether these tokens end at this place."""
        words = words.split()
        return [token.text for token in self.tokens[max(0, self.index - len(words)):self.index]] == words


@dataclass
class Member:
    """An enumerator and its value, or a field or parameter and its type."""
    name: str
    value: object
    line: int


@dataclass
class Declaration:
    """An enum, a struct, or a function with its result."""
    name: str
    file: str
    line: int
    members: list = field(default_factory=list)
    result: object = None


def enumerators(reader):
    """The enumerators from after the `{` to past the `}`, in C, C# or Kotlin."""
    members, value = [], 0
    while not reader.accept("}"):
        line, name = reader.line, reader.name()
        if reader.accept("="):
            value = reader.number()
        members.append(Member(name, value, line))
        value += 1
        if not reader.accept(","):
            reader.take("}")
            break
    return members


def parameters(reader, parameter):
    """The parameters from after the `(` to past the `)`."""
    members = []
    while not reader.accept(")"):
        members.append(parameter(reader))
        if not reader.accept(","):
            reader.take(")")
            break
    return members


# The C headers. A type is its name and its stars, or for a function pointer its result and parameters.


@dataclass
class CType:
    name: str
    stars: int
    at: str  # The file and the line.


@dataclass
class CFunctionPointer:
    result: CType
    parameters: list


@dataclass
class CArray:
    element: CType


def c_type(reader):
    at = f"{reader.file}:{reader.line}"
    reader.accept("const")
    reader.accept("struct", "enum", "union")
    name, stars = reader.name(), 0
    while True:
        if reader.accept("*"):
            stars += 1
        elif not reader.accept("const"):
            return CType(name, stars, at)


def c_variable(reader):
    """A field or a parameter: a type and a name."""
    line, kind = reader.line, c_type(reader)
    if reader.accept("("):
        reader.take("*")
        name = reader.name()
        reader.take(") (")
        return Member(name, CFunctionPointer(kind, parameters(reader, c_variable)), line)
    name = reader.name()
    if reader.accept("["):
        reader.number()
        reader.take("]")
        kind = CArray(kind)
    return Member(name, kind, line)


HEADER_DIRECTIVE = re.compile(
    r"#(ifndef|define) MATH_MOTIF\w*_H|#include [<\"][\w.]+[>\"]|#ifdef __cplusplus|#if defined\(_WIN32\)|#endif( *(//|/\*).*)?")
HEADER_NUMBER = re.compile(r"#define (MML_\w+) (\d+)")


class Headers:
    def __init__(self, *sources):
        """`sources` are pairs of a file's name and its text."""
        self.enums, self.structs, self.unions, self.functions, self.numbers = {}, {}, {}, {}, {}
        for file, text in sources:
            self.read(Reader(file, text))

    def read(self, reader):
        is_extern = False
        while not reader.done:
            line = reader.line
            if reader.token.text.startswith("#"):
                directive = reader.token.text.strip()
                number = HEADER_NUMBER.fullmatch(directive)
                if number:
                    self.numbers[number[1]] = Declaration(number[1], reader.file, line, result=int(number[2]))
                elif not HEADER_DIRECTIVE.fullmatch(directive):
                    reader.fail("a directive that this test knows")
                reader.next()
            elif reader.accept("extern"):
                reader.take('"C" {')
                is_extern = True
            elif is_extern and reader.accept("}"):
                is_extern = False
            elif reader.accept("typedef"):
                self.type(reader, line)
            else:
                result, name = c_type(reader), reader.name()
                reader.take("(")
                if reader.accept("void"):
                    reader.take(")")
                    members = []
                else:
                    members = parameters(reader, c_variable)
                reader.take(";")
                self.functions[name] = Declaration(name, reader.file, line, members, result)

    def type(self, reader, line):
        kinds = {"enum": self.enums, "struct": self.structs, "union": self.unions}
        if reader.token.text not in kinds:
            reader.fail("`enum`, `struct` or `union`")
        kind, name, members = reader.next(), reader.name(), []
        if reader.accept("{"):
            if kind == "enum":
                members = enumerators(reader)
            else:
                while not reader.accept("}"):
                    members.append(c_variable(reader))
                    reader.take(";")
        reader.take(f"{name} ;")
        kinds[kind][name] = Declaration(name, reader.file, line, members)

    def enum(self, name):
        """The enum's enumerators without its prefix, and without the `COUNT` that says how many they are."""
        if name not in self.enums:
            raise NotUnderstood(f"{CORE_HEADER}: has no enum `{name}`, which a binding copies")
        source = self.enums[name]
        prefix = "MML_" + screaming(name.removeprefix("MML")) + "_"
        members = []
        for member in source.members:
            if not member.name.startswith(prefix):
                raise NotUnderstood(f"{source.file}:{member.line}: `{member.name}` of `{name}` does not start with `{prefix}`")
            members.append(Member(member.name.removeprefix(prefix), member.value, member.line))
        if members and members[-1].name == "COUNT":
            members.pop()
        return Declaration(name, source.file, source.line, members)


# C#


def csharp_type(reader):
    """A type, spelled with no spaces but those after `delegate*` and commas."""
    name = reader.name()
    if name == "delegate":
        reader.take("* unmanaged <")
        arguments = [csharp_type(reader)]
        while reader.accept(","):
            arguments.append(csharp_type(reader))
        reader.take(">")
        return f"delegate* unmanaged<{', '.join(arguments)}>"
    while reader.accept("*"):
        name += "*"
    return name


def csharp_parameter(reader):
    line = reader.line
    return Member(value=csharp_type(reader), name=reader.name(), line=line)


class CSharpNative:
    """The enums, structs and imports of `Native.cs`."""

    def __init__(self, file, text):
        self.enums, self.structs, self.functions = {}, {}, {}
        reader = Reader(file, text)
        for index, token in enumerate(reader.tokens):
            reader.index = index
            if token.text.startswith("#if"):
                reader.fail("no conditional code")
            elif token.text == "enum":
                declaration = csharp_enum(reader)
                self.enums[declaration.name] = declaration
            elif token.text == "struct":
                self.struct(reader)
            elif token.text == "extern":
                self.function(reader)
            elif token.text in ("DllImport", "LibraryImport"):
                # Every import attribute belongs to an `extern`, which reads it.
                reader.take("DllImport ( Library , CallingConvention = CallingConvention . Cdecl ) ]")
                if reader.accept("["):
                    reader.take("return : MarshalAs ( UnmanagedType . I1 ) ]")
                reader.take("public static extern")

    def struct(self, reader):
        start = reader.index
        while reader.tokens[reader.index - 1].text in ("internal", "public", "unsafe"):
            reader.index -= 1
        if reader.before("]") and not reader.before("[ StructLayout ( LayoutKind . Sequential ) ]"):
            reader.fail("`[StructLayout(LayoutKind.Sequential)]` alone before the struct")
        reader.index = start
        reader.take("struct")
        line, name, members = reader.line, reader.name(), []
        reader.take("{")
        while not reader.accept("}"):
            reader.take("public")
            at, kind = reader.line, csharp_type(reader)
            members.append(Member(reader.name(), kind, at))
            while reader.accept(","):
                members.append(Member(reader.name(), kind, reader.line))
            reader.take(";")
        self.structs[name] = Declaration(name, reader.file, line, members)

    def function(self, reader):
        attribute = "[ DllImport ( Library , CallingConvention = CallingConvention . Cdecl ) ]"
        is_byte = reader.before(f"{attribute} [ return : MarshalAs ( UnmanagedType . I1 ) ] public static")
        if not is_byte and not reader.before(f"{attribute} public static"):
            reader.fail(f"`{attribute}` and `public static` before the function")
        reader.take("extern")
        line, result, name = reader.line, csharp_type(reader), reader.name()
        if is_byte and result == "bool":
            result = "byte"
        reader.take("(")
        members = parameters(reader, csharp_parameter)
        reader.take(";")
        self.functions[name] = Declaration(name, reader.file, line, members, result)


def csharp_enum(reader):
    reader.take("enum")
    line, name = reader.line, reader.name()
    if reader.accept(":"):
        reader.take("int")
    reader.take("{")
    return Declaration(name, reader.file, line, enumerators(reader))


def csharp_enum_named(file, text, name):
    reader = Reader(file, text)
    reader.past(f"enum {name}")
    reader.index -= 2
    return csharp_enum(reader)


def in_csharp(kind, headers, native):
    """What a C type is in C#, by `CSHARP_TYPES` and the rules beside it."""
    if isinstance(kind, CFunctionPointer):
        types = [in_csharp(member.value, headers, native) for member in kind.parameters] + [in_csharp(kind.result, headers, native)]
        return f"delegate* unmanaged<{', '.join(types)}>"
    if isinstance(kind, CArray):
        raise NotUnderstood(f"{kind.element.at}: this test has no C# type for an array of `{kind.element.name}`")
    if kind.name in CSHARP_TYPES:
        name = CSHARP_TYPES[kind.name]
    elif kind.name in headers.enums:
        name = kind.name if kind.name in native.enums else "int"
    elif kind.name in headers.structs or kind.name in headers.unions:
        # By value, the struct has to be there, and its own name says so.
        name = "void" if kind.stars and kind.name not in native.structs else kind.name
    else:
        raise NotUnderstood(f"{kind.at}: `{kind.name}` is not in CSHARP_TYPES of "
                            f"scripts/tests/test_header_mirrors.py; add what it is in C#")
    return name + "*" * kind.stars


# Kotlin


def kotlin_enum_named(file, text, name):
    reader = Reader(file, text)
    reader.past(f"enum class {name} {{")
    line = reader.line
    members = enumerators(reader)
    # An ordinal is a place, so no value can be given.
    return Declaration(name, file, line, members)


def kotlin_type(reader):
    """A type, as its name alone."""
    name = reader.name()
    if reader.accept("<"):
        kotlin_type(reader)
        while reader.accept(","):
            kotlin_type(reader)
        reader.take(">")
    reader.accept("?")
    return name


def in_jni(reader):
    """A type, as what `JNI_TYPES` says it is in C."""
    if reader.token.text != "Array" and reader.token.text not in JNI_TYPES:
        reader.fail("a type of JNI_TYPES")
    name = kotlin_type(reader)
    return "jobjectArray" if name == "Array" else JNI_TYPES[name]


def kotlin_parameter(reader):
    line, name = reader.line, reader.name()
    reader.take(":")
    return Member(name, in_jni(reader), line)


def kotlin_externals(file, text):
    reader, functions = Reader(file, text), {}
    for index in reader.places("external"):
        reader.index = index
        if not reader.before("@ JvmStatic"):
            reader.fail("`@JvmStatic` before `external`")
        reader.take("external fun")
        line, name = reader.line, reader.name()
        reader.take("(")
        members = parameters(reader, kotlin_parameter)
        result = in_jni(reader) if reader.accept(":") else "void"
        if name in functions:
            raise NotUnderstood(f"{file}:{line}: `{name}` is overloaded, which this test does not read")
        functions[name] = Declaration(name, file, line, members, result)
    return functions


def kotlin_constants(file, text):
    """Every `const val`, and its number."""
    reader, members = Reader(file, text), []
    for index in reader.places("const"):
        reader.index = index
        reader.take("const val")
        line, name = reader.line, reader.name()
        reader.take("=")
        members.append(Member(name, reader.number(), line))
    return members


def kotlin_statuses(file, text):
    """The numbers of `Native.failure`, named by the exceptions they give."""
    reader, members = Reader(file, text), []
    reader.past("fun failure ( status : Int , detail : String ? ) : Throwable = when ( status ) {")
    while not reader.accept("else"):
        line, value = reader.line, reader.number()
        reader.take("-> MathLayoutException .")
        members.append(Member(screaming(reader.name()), value, line))
        reader.take("(")
        while not reader.accept(")"):
            if reader.done or reader.token.text in ("(", "{", "->"):
                reader.fail("`)`")
            reader.next()
    return members


def branches(file, text, enum, arrow):
    """The numbers that a `switch` or a `when` gives an enum's members."""
    reader, members = Reader(file, text), []
    for index in reader.places(f"{enum} ."):
        reader.index = index + 2
        line, name = reader.line, reader.name()
        if reader.accept(arrow):
            members.append(Member(screaming(name) if name != name.upper() else name, reader.number(), line))
    return members


# JNI


def jni_functions(file, text):
    """Every `Java_…` definition by its Kotlin name. Conditional code can define one more than once."""
    prefix = "Java_com_vocaro_mathmotif_Native_"
    reader, functions = Reader(file, text), {}
    for index, token in enumerate(reader.tokens):
        if not token.text.startswith("Java_"):
            continue
        reader.index = index - 3
        reader.take("JNIEXPORT")
        result = reader.name()
        reader.take("JNICALL")
        # In a JNI name `_1` is an underscore, and any other `_` followed by a digit is an escape.
        name = token.text.removeprefix(prefix).replace("_1", "\0")
        if not token.text.startswith(prefix) or "_" in name:
            reader.fail(f"a function named `{prefix}…`")
        reader.next()
        name = name.replace("\0", "_")
        reader.take("( JNIEnv * env , jclass type")
        members = []
        while reader.accept(","):
            line = reader.line
            members.append(Member(value=reader.name(), name=reader.name(), line=line))
        reader.take(") {")
        functions.setdefault(name, []).append(Declaration(name, file, token.line, members, result))
    return functions


# Swift


def swift_cases(file, text, name):
    reader = Reader(file, text)
    reader.past(f"enum {name} :")
    while not reader.accept("{"):
        reader.name()
        reader.accept(",")
    start, members = reader.line, []
    while not reader.accept("}"):
        reader.take("case")
        while True:
            line, case = reader.line, reader.name()
            if reader.accept("="):
                if not reader.token.text.startswith('"'):
                    reader.fail("a string")
                reader.next()
            members.append(Member(case, len(members), line))
            if not reader.accept(","):
                break
    return Declaration(name, file, start, members)


class SwiftWords:
    """The words that `RustSpeech.swift` lists by hand for a vocabulary, as `MMLWord` names them."""

    def __init__(self, file, text, types_file, types):
        self.reader, self.types_file, self.types = Reader(file, text), types_file, types
        reader = self.reader
        reader.past("let accents = accents ( words . accents )")
        reader.past("let names = accents . map {")
        symbols = self.list("func symbols ( _ words : MathSymbols ) -> [ String ] {")
        accents = self.list("func accents ( _ words : MathAccents ) -> [ MathAccent ] {")
        spatial = self.list("func spatial ( _ words : MathSpatialWords ) -> [ String ] {")
        self.parts = {
            "symbols": symbols, "spatial": spatial,
            "names": [Member(f"ACCENT_{word.name}", None, word.line) for word in accents],
        }
        reader.past("let all =")
        line, words = reader.line, self.sum()
        reader.take("precondition ( all . count ==")
        members = [Member(word.name, place, word.line) for place, word in enumerate(words)]
        self.declaration = Declaration("the list of words", file, line, members)

    def list(self, function):
        self.reader.past(function)
        words = self.sum()
        self.reader.take("}")
        return words

    def sum(self):
        words = self.term()
        while self.reader.accept("+"):
            words += self.term()
        return words

    def term(self):
        reader, line = self.reader, self.reader.line
        if reader.accept("["):
            return self.literal()
        name = reader.name()
        if name in ("symbols", "spatial"):
            reader.take(f"( words . {name} )")
            return list(self.parts[name])
        if name == "names":
            return list(self.parts[name])
        if name == "words":
            reader.take(". digits")
            return [Member(f"DIGIT{digit}", None, line) for digit in range(10)]
        if not name[0].isupper():
            reader.index -= 1
            reader.fail("a list of words")
        reader.take(". allCases . map { words .")
        prefixes = {"alignments": "ALIGNMENT_", "locations": "LOCATION_", "frames": "FRAME_"}
        if reader.token.text not in prefixes:
            reader.fail("a table of words that this test knows")
        table = reader.name()
        reader.take('[ $ 0 ] ?? "" }')
        cases = [case.name for case in swift_cases(self.types_file, self.types, name).members]
        if table == "locations":
            unknown = [case for case in cases if case not in SWIFT_LOCATIONS]
            if unknown:
                raise NotUnderstood(f"{self.types_file}: `{name}.{unknown[0]}` is not in SWIFT_LOCATIONS of "
                                    f"scripts/tests/test_header_mirrors.py")
        return [Member(prefixes[table] + (SWIFT_LOCATIONS[case] if table == "locations" else screaming(case)), None, line) for case in cases]

    def literal(self):
        reader, words, strikes = self.reader, [], False
        while not reader.accept("]"):
            line = reader.line
            if reader.token.text.startswith('"'):
                strikes = True
                key = reader.token.text.strip('"')
                if key not in SWIFT_STRIKES:
                    reader.fail("a strike of SWIFT_STRIKES")
                reader.next()
                words.append(Member(f"STRIKE_{SWIFT_STRIKES[key]}", None, line))
            else:
                reader.take("words .")
                words.append(Member(screaming(reader.name()), None, line))
            if not reader.accept(","):
                reader.take("]")
                break
        if strikes:
            reader.take('. map { words . strikes [ $ 0 ] ?? "" }')
        return words


# Comparing. Each gives what differs, one message each, with the file to edit.


def advice(copy, source):
    text = f"Edit {copy}, the copy, to match {source}, the source"
    return text + (", which is generated and not edited by hand." if source.endswith(".h") else ".")


def compare_names(source, copy, naming, what):
    """What is missing, left over or out of order."""
    fix = advice(copy.file, source.file)
    wanted = [naming(member.name) for member in source.members]
    have = [member.name for member in copy.members]
    problems = [f"{copy.file}:{copy.line}: {copy.name} has no {what} `{name}`, which `{source.name}` has at "
                f"{source.file}:{member.line}. {fix}"
                for name, member in zip(wanted, source.members) if name not in have]
    problems += [f"{copy.file}:{member.line}: {copy.name} has a {what} `{member.name}`, which `{source.name}` at "
                 f"{source.file}:{source.line} has not. {fix}"
                 for member in copy.members if member.name not in wanted]
    problems += [f"{copy.file}:{member.line}: {copy.name} has the {what} `{member.name}` more than once. {fix}"
                 for place, member in enumerate(copy.members) if member.name in have[:place]]
    if not problems:
        for place, (name, ours, member) in enumerate(zip(wanted, source.members, copy.members)):
            if name != member.name:
                problems.append(f"{copy.file}:{member.line}: {what} {place} of {copy.name} is `{member.name}`, but "
                                f"`{name}` in `{source.name}` at {source.file}:{ours.line}. {fix}")
                break
    return problems


def compare_enums(source, copy, naming):
    problems = compare_names(source, copy, naming, "enumerator")
    if not problems:
        problems = [f"{copy.file}:{theirs.line}: `{theirs.name}` of {copy.name} is {theirs.value}, but {ours.value} in "
                    f"`{source.name}` at {source.file}:{ours.line}. {advice(copy.file, source.file)}"
                    for ours, theirs in zip(source.members, copy.members) if ours.value != theirs.value]
    return problems


def compare_numbers(source, file, members, left_out):
    """Bare numbers that a binding names itself, each once, and the enumerators it leaves out on purpose."""
    known = {member.name: member for member in source.members}
    fix = advice(file, source.file)
    problems = []
    for member in members:
        if member.name not in known:
            problems.append(f"{file}:{member.line}: `{member.name}` is not in `{source.name}` at {source.file}:{source.line}. {fix}")
        elif member.value != known[member.name].value:
            problems.append(f"{file}:{member.line}: `{member.name}` is {member.value}, but {known[member.name].value} in "
                            f"`{source.name}` at {source.file}:{known[member.name].line}. {fix}")
    names = {member.name for member in members}
    problems += [f"{file}: has no number for `{name}` of `{source.name}`, at {source.file}:{member.line}. {fix} If its `else` "
                 f"is right for this one, say so in scripts/tests/test_header_mirrors.py."
                 for name, member in known.items() if name not in names | left_out]
    problems += [f"scripts/tests/test_header_mirrors.py: `{name}` is left out of {file}, but `{source.name}` at "
                 f"{source.file}:{source.line} has none." for name in sorted(left_out - set(known))]
    return problems


def compare_functions(source, copy, translate, naming):
    fix = advice(copy.file, source.file)
    at = f"{source.file}:{source.line}"
    problems = []
    if (wanted := translate(source.result)) != copy.result:
        problems.append(f"{copy.file}:{copy.line}: `{copy.name}` returns `{copy.result}`, not `{wanted}` as {at} says. {fix}")
    if len(source.members) != len(copy.members):
        problems.append(f"{copy.file}:{copy.line}: `{copy.name}` takes {len(copy.members)} parameters, not the "
                        f"{len(source.members)} of {at}. {fix}")
        return problems
    for place, (ours, theirs) in enumerate(zip(source.members, copy.members), 1):
        if (wanted := translate(ours.value)) != theirs.value:
            problems.append(f"{copy.file}:{theirs.line}: parameter {place} of `{copy.name}`, `{theirs.name}`, is `{theirs.value}`, "
                            f"not `{wanted}` as `{ours.name}` at {source.file}:{ours.line} says. {fix}")
    # A copy can name a parameter as it likes, but two of one type that changed places show by their names.
    ours, theirs = [naming(member.name) for member in source.members], [member.name for member in copy.members]
    if [name for name in ours if name in theirs] != [name for name in theirs if name in ours]:
        problems.append(f"{copy.file}:{copy.line}: `{copy.name}` takes ({', '.join(theirs)}), in another order than "
                        f"({', '.join(ours)}) of {at}. {fix}")
    return problems


def compare_structs(headers, native):
    problems = []
    for name, copy in native.structs.items():
        source = headers.structs.get(name)
        if not source:
            problems.append(f"{copy.file}:{copy.line}: the struct `{name}` is in neither header. Remove it or correct its name.")
            continue
        problems += compare_names(source, copy, pascal, "field")
        theirs = {member.name: member for member in copy.members}
        for member in source.members:
            field_name = pascal(member.name)
            if field_name not in theirs:
                continue
            wanted = in_csharp(member.value, headers, native)
            if wanted != theirs[field_name].value:
                problems.append(f"{copy.file}:{theirs[field_name].line}: `{name}.{field_name}` is `{theirs[field_name].value}`, not `{wanted}` "
                                f"as `{member.name}` at {source.file}:{member.line} says. {advice(copy.file, source.file)}")
    return problems


def compare_imports(headers, native, file, not_imported):
    problems = []
    for name, copy in native.functions.items():
        source = headers.functions.get(name)
        if source:
            problems += compare_functions(source, copy, lambda kind: in_csharp(kind, headers, native), camel)
        else:
            problems.append(f"{copy.file}:{copy.line}: imports `{name}`, which neither header declares. Remove it or correct its name.")
    problems += [f"{file}: does not import `{name}`, declared at {source.file}:{source.line}. Import it, or add it to NOT_IN_CSHARP in "
                 f"scripts/tests/test_header_mirrors.py with the reason."
                 for name, source in headers.functions.items() if name not in native.functions and name not in not_imported]
    problems += [f"scripts/tests/test_header_mirrors.py: NOT_IN_CSHARP has `{name}`, which neither header declares. Remove it."
                 for name in sorted(not_imported - set(headers.functions))]
    return problems


def compare_stated_numbers(headers, copies, text_of):
    """`copies` is as NUMBER_COPIES, and `text_of` gives the text of a file."""
    here = "scripts/tests/test_header_mirrors.py"
    problems = [f"{source.file}:{source.line}: defines `{name}`, and {here} does not say where the bindings state it again. "
                f"Add it to NUMBER_COPIES with each place, or with none."
                for name, source in headers.numbers.items() if name not in copies]
    problems += [f"{here}: NUMBER_COPIES has `{name}`, which neither header defines. Remove it."
                 for name in sorted(set(copies) - set(headers.numbers))]
    for name, places in copies.items():
        source = headers.numbers.get(name)
        for file, before in places if source else ():
            text = text_of(file)
            found = [(text.count("\n", 0, match.start()) + 1, int(match[1])) for match in re.finditer(re.escape(before) + r"(\d+)\b", text)]
            if len(found) != 1:
                problems.append(f"{file}: has `{before.strip()}` with a number {len(found)} times, and not once. It states `{name}`, defined at "
                                f"{source.file}:{source.line}: state it there, or correct NUMBER_COPIES in {here}.")
            elif found[0][1] != source.result:
                problems.append(f"{file}:{found[0][0]}: states {found[0][1]}, but `{name}` is {source.result} at {source.file}:{source.line}. "
                                f"{advice(file, source.file)}")
    return problems


def compare_jni(externals, definitions, kotlin_file, jni_file):
    problems = []
    for name, source in externals.items():
        if name not in definitions:
            problems.append(f"{jni_file}: does not define `{name}`, declared at {source.file}:{source.line}. {advice(jni_file, kotlin_file)}")
        for copy in definitions.get(name, []):
            problems += compare_functions(source, copy, lambda kind: kind, lambda name: screaming(name).lower())
    problems += [f"{jni_file}:{copies[0].line}: defines `{name}`, which {kotlin_file} does not declare. {advice(jni_file, kotlin_file)}"
                 for name, copies in definitions.items() if name not in externals]
    return problems


class MirrorCase(unittest.TestCase):
    def none(self, problems):
        if problems:
            self.fail("\n" + "\n".join(problems))

    def one(self, problems, *parts):
        """One problem, whose message has all of these."""
        self.assertEqual(len(problems), 1, problems)
        for part in parts:
            self.assertIn(part, problems[0])


HEADER = """
#ifndef MATH_MOTIF_H
#define MATH_MOTIF_H
#include <stdint.h>
// A comment; with { punctuation.
typedef enum MMLStatus {
    MML_STATUS_OK,
    // The user's fault.
    MML_STATUS_LIMIT_EXCEEDED,
    MML_STATUS_INTERNAL,
} MMLStatus;
typedef enum MMLWord { MML_WORD_PLUS, MML_WORD_DIGIT0, MML_WORD_COUNT, } MMLWord;
typedef struct MMLNode MMLNode;
typedef struct MMLHidden { double points[3]; } MMLHidden;
typedef struct MMLShape {
    const char *data;
    size_t byte_length;
    bool (*ink)(void *context, enum MMLWord word, const struct MMLHidden *hidden, struct MMLNode **result);
} MMLShape;
#ifdef __cplusplus
extern "C" {
#endif // __cplusplus
enum MMLStatus mml_parse(const uint8_t *data, size_t length, struct MMLNode **result);
bool mml_flag(struct MMLShape shape, double first_width, double last_width);
void mml_unused(void);
#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus
#endif  /* MATH_MOTIF_H */
"""

IMPORT = "[DllImport(Library, CallingConvention = CallingConvention.Cdecl)]"
NATIVE = f"""
internal enum MMLStatus : int {{ Ok, LimitExceeded, Internal, }}
internal struct MMLNode {{ }}
[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLShape
{{
    public byte* Data;
    public nuint ByteLength;
    public delegate* unmanaged<void*, int, void*, MMLNode**, byte> Ink;
}}
internal static unsafe class Native
{{
    {IMPORT}
    public static extern MMLStatus mml_parse(byte* data, nuint length, MMLNode** result);

    {IMPORT}
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool mml_flag(MMLShape shape, double firstWidth, double lastWidth);
}}
"""


class CSharpComparisonTests(MirrorCase):
    def compare(self, header=HEADER, native=NATIVE, not_imported=frozenset({"mml_unused"})):
        headers, copy = Headers(("a.h", header)), CSharpNative("Native.cs", native)
        problems = compare_enums(headers.enum("MMLStatus"), copy.enums["MMLStatus"], pascal)
        return problems + compare_structs(headers, copy) + compare_imports(headers, copy, "Native.cs", set(not_imported))

    def changed(self, text, old, new):
        self.assertEqual(text.count(old), 1, old)
        return text.replace(old, new)

    def test_a_faithful_copy_passes(self):
        self.none(self.compare())

    def test_a_reordered_field(self):
        native = self.changed(NATIVE, "public byte* Data;\n    public nuint ByteLength;", "public nuint ByteLength;\n    public byte* Data;")
        self.one(self.compare(native=native), "Native.cs:7", "field 0", "`ByteLength`", "`Data`", "a.h:16", "Edit Native.cs, the copy")

    def test_a_missing_and_an_extra_field(self):
        self.one(self.compare(native=self.changed(NATIVE, "public nuint ByteLength;", "")), "no field `ByteLength`", "a.h:17")
        self.one(self.compare(native=self.changed(NATIVE, "public nuint ByteLength;", "public nuint ByteLength, Extra;")), "`Extra`")

    def test_a_changed_field_type(self):
        self.one(self.compare(native=self.changed(NATIVE, "nuint ByteLength", "uint ByteLength")), "`uint`, not `nuint`")
        self.one(self.compare(native=self.changed(NATIVE, "int, void*, MMLNode**", "int, MMLNode**, void*")), "MMLShape.Ink")

    def test_a_missing_reordered_or_renumbered_enumerator(self):
        self.one(self.compare(native=self.changed(NATIVE, "LimitExceeded, ", "")), "no enumerator `LimitExceeded`", "a.h:9")
        self.one(self.compare(native=self.changed(NATIVE, "Ok, LimitExceeded", "LimitExceeded, Ok")), "enumerator 0")
        self.one(self.compare(header=self.changed(HEADER, "MML_STATUS_INTERNAL,", "MML_STATUS_INTERNAL = 7,")), "is 2, but 7")

    def test_a_changed_signature(self):
        self.one(self.compare(native=self.changed(NATIVE, "nuint length", "uint length")), "parameter 2", "`uint`, not `nuint`")
        self.one(self.compare(native=self.changed(NATIVE, "extern MMLStatus", "extern int")), "returns `int`, not `MMLStatus`")
        self.one(self.compare(native=self.changed(NATIVE, "nuint length, ", "")), "2 parameters, not the 3")
        self.one(self.compare(native=self.changed(NATIVE, "double firstWidth, double lastWidth", "double lastWidth, double firstWidth")),
                 "another order")
        self.one(self.compare(native=self.changed(NATIVE, "[return: MarshalAs(UnmanagedType.I1)]", "")), "returns `bool`, not `byte`")

    def test_an_added_function(self):
        header = self.changed(HEADER, "void mml_unused(void);", "void mml_unused(void);\nuint32_t mml_added(int64_t number);")
        self.one(self.compare(header=header), "does not import `mml_added`", "a.h:26")
        added = f"{IMPORT}\n    public static extern uint mml_added(long number);\n\n    {IMPORT}\n    public static extern MMLStatus"
        native = self.changed(NATIVE, f"{IMPORT}\n    public static extern MMLStatus", added)
        self.none(self.compare(header=header, native=native))
        self.one(self.compare(native=native), "imports `mml_added`, which neither header declares")

    def test_the_list_of_functions_not_imported(self):
        self.one(self.compare(not_imported={"mml_unused", "mml_gone"}), "`mml_gone`")
        self.one(self.compare(not_imported=set()), "`mml_unused`")

    def test_what_is_not_understood_fails(self):
        for header, native, message in (
            (HEADER.replace("size_t byte_length", "wchar_t byte_length"), NATIVE, r"a.h:17: `wchar_t` is not in CSHARP_TYPES"),
            (HEADER.replace("double first_width", "unsigned int first_width"), NATIVE, r"a.h:24: expected"),
            (HEADER.replace("#include <stdint.h>", "#define MML_LIMIT 3u"), NATIVE, r"a.h:4: expected a directive"),
            (HEADER.replace("#include <stdint.h>", "#define LIMIT 3"), NATIVE, r"a.h:4: expected a directive"),
            (HEADER.replace("size_t byte_length", "size_t byte_length : 3"), NATIVE, r"a.h:17: expected `;`"),
            (HEADER, NATIVE.replace("LayoutKind.Sequential", "LayoutKind.Explicit"), r"Native.cs:5: expected"),
            (HEADER, NATIVE.replace("public nuint", "[FieldOffset(8)] public nuint"), r"Native.cs:8: expected `public`"),
            (HEADER, NATIVE.replace("enum MMLStatus : int", "enum MMLStatus : byte"), r"Native.cs:2: expected `int`"),
            (HEADER, NATIVE.replace(IMPORT, '[DllImport("other")]', 1), r"Native.cs:1[34]: expected"),
            (HEADER, NATIVE.replace("nuint length", "ref nuint length"), r"Native.cs:14: expected `\)`"),
            (HEADER, NATIVE + '"open', r"Native.cs:\d+: cannot read"),
        ):
            with self.subTest(message), self.assertRaisesRegex(NotUnderstood, message):
                self.compare(header=header, native=native)


KOTLIN_NATIVE = """
internal object Native {
    /** An `external` in a comment. */
    @JvmStatic external fun parse(data: ByteArray, isDisplay: Boolean, hasForms: Boolean): Array<String>?
    @JvmStatic external fun free(
        pointer: Long, source: Any?,
    )
    @JvmStatic
    fun failure(status: Int, detail: String?): Throwable = when (status) {
        1 -> MathLayoutException.LimitExceeded(detail ?: "")
        else -> MathLayoutException.InvalidMarkup("internal error")
    }
}
"""
JNI_SOURCE = """
#define SOMETHING(x) \\
    Java_nothing(x)
JNIEXPORT jobjectArray JNICALL Java_com_vocaro_mathmotif_Native_parse(JNIEnv *env, jclass type, jbyteArray data,
                                                                      jboolean is_display, jboolean has_forms) {
}
JNIEXPORT void JNICALL Java_com_vocaro_mathmotif_Native_free(JNIEnv *env, jclass type, jlong pointer, jobject source) { }
"""


class KotlinComparisonTests(MirrorCase):
    def compare(self, kotlin=KOTLIN_NATIVE, jni=JNI_SOURCE):
        return compare_jni(kotlin_externals("Native.kt", kotlin), jni_functions("jni.c", jni), "Native.kt", "jni.c")

    def test_a_faithful_copy_passes(self):
        self.none(self.compare())

    def test_a_changed_signature(self):
        self.one(self.compare(jni=JNI_SOURCE.replace("jlong pointer", "jint pointer")), "jni.c:7", "`jint`, not `jlong`", "Native.kt:6")
        self.one(self.compare(kotlin=KOTLIN_NATIVE.replace("hasForms: Boolean", "hasForms: Boolean, more: Int")), "3 parameters, not the 4")
        self.one(self.compare(kotlin=KOTLIN_NATIVE.replace("Array<String>?", "String")), "returns `jobjectArray`, not `jstring`")
        self.one(self.compare(jni=JNI_SOURCE.replace("is_display, jboolean has_forms", "has_forms, jboolean is_display")), "another order")

    def test_an_extra_function_on_either_side(self):
        self.one(self.compare(kotlin=KOTLIN_NATIVE.replace("external fun free", "external fun release")
                              + "@JvmStatic external fun free(pointer: Long, source: Any)"), "does not define `release`")
        self.one(self.compare(jni=JNI_SOURCE + JNI_SOURCE.splitlines()[-1].replace("_free", "_other")), "defines `other`")

    def test_what_is_not_understood_fails(self):
        for kotlin, jni, message in (
            (KOTLIN_NATIVE.replace("pointer: Long", "pointer: ULong"), JNI_SOURCE, "Native.kt:6: expected a type of JNI_TYPES, found `ULong`"),
            (KOTLIN_NATIVE.replace("@JvmStatic external fun parse", "external fun parse"), JNI_SOURCE, "Native.kt:4: expected `@JvmStatic`"),
            (KOTLIN_NATIVE, JNI_SOURCE.replace("Native_free", "Other_free"), "jni.c:7: expected a function named"),
            (KOTLIN_NATIVE, JNI_SOURCE.replace("jclass type, jlong", "jobject self, jlong"), "jni.c:7: expected `jclass`"),
        ):
            with self.subTest(message), self.assertRaisesRegex(NotUnderstood, message):
                self.compare(kotlin, jni)

    def test_enums_by_ordinal(self):
        source = Headers(("a.h", HEADER)).enum("MMLWord")
        for text, message in (("PLUS, DIGIT0,", None), ("PLUS, DIGIT0, DIGIT1", "`DIGIT1`"), ("DIGIT0, PLUS", "enumerator 0"),
                              ("PLUS", "no enumerator `DIGIT0`")):
            with self.subTest(text):
                problems = compare_enums(source, kotlin_enum_named("a.kt", f"enum class MathWord {{ {text} }}", "MathWord"), str)
                self.one(problems, message) if message else self.none(problems)

    def test_bare_numbers(self):
        source = Headers(("a.h", HEADER)).enum("MMLStatus")

        def compare(text, left_out=frozenset({"OK", "INTERNAL"})):
            return compare_numbers(source, "Native.kt", kotlin_statuses("Native.kt", text), set(left_out))
        self.none(compare(KOTLIN_NATIVE))
        self.one(compare(KOTLIN_NATIVE.replace("1 ->", "2 ->")), "Native.kt:10", "is 2, but 1", "a.h:9")
        self.one(compare(KOTLIN_NATIVE, {"OK"}), "no number for `INTERNAL`")
        self.one(compare(KOTLIN_NATIVE, {"OK", "INTERNAL", "GONE"}), "`GONE`")
        constants = kotlin_constants("Drawing.kt", "const val LIMIT_EXCEEDED = 1\nconst val OTHER = 0")
        self.one(compare_numbers(source, "Drawing.kt", constants, {"OK", "INTERNAL"}), "Drawing.kt:2", "`OTHER` is not in")
        self.assertEqual([(each.name, each.value) for each in branches("a.cs", "Way.LeftTop => 1u, Way.Down => 2u, Way.Up", "Way", "=>")],
                         [("LEFT_TOP", 1), ("DOWN", 2)])


class StatedNumberTests(MirrorCase):
    HEADERS = (("a.h", HEADER.replace("#include <stdint.h>", "#define MML_ABI_VERSION 3")),)
    COPIES = {"MML_ABI_VERSION": (("Native.kt", "const val INTERFACE_VERSION = "), ("Native.cs", "const uint InterfaceVersion = "))}
    FILES = {"Native.kt": "internal object Native {\n    const val INTERFACE_VERSION = 3\n}\n",
             "Native.cs": "class Native\n{\n\n    private const uint InterfaceVersion = 3;\n}\n"}

    def compare(self, headers=HEADERS, copies=None, **files):
        return compare_stated_numbers(Headers(*headers), self.COPIES if copies is None else copies, {**self.FILES, **files}.__getitem__)

    def test_the_same_number_everywhere_passes(self):
        self.none(self.compare())

    def test_another_number_in_a_binding(self):
        self.one(self.compare(**{"Native.cs": self.FILES["Native.cs"].replace("= 3", "= 2")}),
                 "Native.cs:4: states 2", "`MML_ABI_VERSION` is 3 at a.h:4", "Edit Native.cs")
        self.one(self.compare(headers=(("a.h", self.HEADERS[0][1].replace("VERSION 3", "VERSION 30")),), copies={"MML_ABI_VERSION": self.COPIES["MML_ABI_VERSION"][:1]}),
                 "Native.kt:2: states 3", "is 30 at a.h:4")

    def test_a_binding_that_does_not_state_it_once(self):
        self.one(self.compare(**{"Native.kt": "internal object Native\n"}), "Native.kt: has `const val INTERFACE_VERSION =` with a number 0 times")
        self.one(self.compare(**{"Native.kt": self.FILES["Native.kt"] * 2}), "2 times")

    def test_a_number_that_is_not_listed_or_not_defined(self):
        self.one(self.compare(copies={}), "a.h:4: defines `MML_ABI_VERSION`", "NUMBER_COPIES")
        self.none(self.compare(copies={"MML_ABI_VERSION": ()}))
        self.one(self.compare(headers=(("a.h", HEADER),)), "NUMBER_COPIES has `MML_ABI_VERSION`, which neither header defines")


SWIFT_SPEECH = """
let accents = accents(words.accents)
let names = accents.map { accent in }
let all = symbols(words.symbols) + names + spatial(words.spatial) + [words.endStack]
precondition(all.count == Int(MML_WORD_COUNT.rawValue))
private static func symbols(_ words: MathSymbols) -> [String] {
    [words.plus, words.notEqual]
}
private static func accents(_ words: MathAccents) -> [MathAccent] { [words.doubleDot] }
private static func spatial(_ words: MathSpatialWords) -> [String] {
    words.digits + [words.point]
        + CarryLocation.allCases.map { words.locations[$0] ?? "" }
        + ["verticalstrike"].map { words.strikes[$0] ?? "" }
        + LongDivision.allCases.map { words.frames[$0] ?? "" }
}
"""
SWIFT_TYPES = """
public enum CarryLocation: String, CaseIterable, Sendable { case w, nw }
public enum LongDivision: String, CaseIterable { case leftTop = "lefttop"
    case rightTop = "righttop" }
"""


class SwiftComparisonTests(MirrorCase):
    def compare(self, speech=SWIFT_SPEECH, types=SWIFT_TYPES):
        words = ["PLUS", "NOT_EQUAL", "ACCENT_DOUBLE_DOT", *(f"DIGIT{digit}" for digit in range(10)), "POINT", "LOCATION_WEST",
                 "LOCATION_NORTH_WEST", "STRIKE_VERTICAL", "FRAME_LEFT_TOP", "FRAME_RIGHT_TOP", "END_STACK", "COUNT"]
        header = f"typedef enum MMLWord {{ {', '.join('MML_WORD_' + word for word in words)} }} MMLWord;"
        return compare_enums(Headers(("a.h", header)).enum("MMLWord"), SwiftWords("a.swift", speech, "b.swift", types).declaration, str)

    def test_the_list_of_words(self):
        self.none(self.compare())
        self.one(self.compare(SWIFT_SPEECH.replace("words.plus, words.notEqual", "words.notEqual, words.plus")), "a.swift:7", "enumerator 0")
        self.one(self.compare(SWIFT_SPEECH.replace(", words.notEqual", "")), "no enumerator `NOT_EQUAL`")
        self.one(self.compare(types=SWIFT_TYPES.replace("case w, nw", "case nw, w")), "enumerator 14")

    def test_what_is_not_understood_fails(self):
        for speech, types, message in (
            (SWIFT_SPEECH.replace("+ [words.point]", "+ extra"), SWIFT_TYPES, r"a.swift:11: expected"),
            (SWIFT_SPEECH.replace("words.locations", "words.places"), SWIFT_TYPES, r"a.swift:12: expected a table"),
            (SWIFT_SPEECH.replace('"verticalstrike"', '"otherstrike"'), SWIFT_TYPES, r"a.swift:13: expected a strike"),
            (SWIFT_SPEECH, SWIFT_TYPES.replace("w, nw", "w, up"), r"`CarryLocation.up` is not in SWIFT_LOCATIONS"),
        ):
            with self.subTest(message), self.assertRaisesRegex(NotUnderstood, message):
                self.compare(speech, types)


class RepositoryTests(MirrorCase):
    """The files as they are."""

    @classmethod
    def setUpClass(cls):
        cls.headers = Headers(*(cls.source(file) for file in (CORE_HEADER, WINDOWS_HEADER)))
        cls.native = CSharpNative(*cls.source(f"{DOTNET}/Native.cs"))

    @staticmethod
    def source(file):
        return file, (ROOT / file).read_text(encoding="utf-8")

    def test_csharp_structs(self):
        self.assertTrue(self.native.structs)
        self.none(compare_structs(self.headers, self.native))

    def test_csharp_enums(self):
        problems = []
        for copy in self.native.enums.values():
            problems += compare_enums(self.headers.enum(copy.name), copy, pascal)
        for source, copy in (("MMLPhrase", "MathPhrase"), ("MMLWord", "MathWord"), ("MMLScriptPosition", "MathScriptPosition")):
            problems += compare_enums(self.headers.enum(source), csharp_enum_named(*self.source(f"{DOTNET}/MathSpeech.cs"), copy), pascal)
        file, text = self.source(f"{DOTNET}/MathLayout.cs")
        problems += compare_numbers(self.headers.enum("MMLStretch"), file, branches(file, text, "MathImageStretchDirection", "=>"), STRETCH_ELSE)
        self.none(problems)

    def test_csharp_imports(self):
        self.assertTrue(self.native.functions)
        self.none(compare_imports(self.headers, self.native, f"{DOTNET}/Native.cs", NOT_IN_CSHARP))

    def test_numbers_that_bindings_state_again(self):
        self.assertIn("MML_ABI_VERSION", self.headers.numbers)
        self.none(compare_stated_numbers(self.headers, NUMBER_COPIES, lambda file: self.source(file)[1]))

    def test_kotlin_enums(self):
        problems = []
        for source, copy in (("MMLPhrase", "MathPhrase"), ("MMLWord", "MathWord"), ("MMLScriptPosition", "MathScriptPosition")):
            problems += compare_enums(self.headers.enum(source), kotlin_enum_named(*self.source(f"{KOTLIN}/MathSpeech.kt"), copy), str)
        file, text = self.source(f"{KOTLIN}/MathLayout.kt")
        problems += compare_numbers(self.headers.enum("MMLStretch"), file, branches(file, text, "MathImageStretchDirection", "->"), STRETCH_ELSE)
        self.none(problems)

    def test_kotlin_statuses(self):
        file, text = self.source(f"{KOTLIN}/Native.kt")
        self.none(compare_numbers(self.headers.enum("MMLStatus"), file, kotlin_statuses(file, text), KOTLIN_STATUS_ELSE))

    def test_kotlin_command_kinds_and_path_verbs(self):
        file, text = self.source(f"{KOTLIN}/Drawing.kt")
        kinds, verbs = self.headers.enum("MMLCommandKind"), self.headers.enum("MMLPathVerb")
        of_verbs = {member.name for member in verbs.members}
        constants = kotlin_constants(file, text)
        # A constant that is neither goes with the kinds, which have no such name either.
        self.none(compare_numbers(kinds, file, [each for each in constants if each.name not in of_verbs], KOTLIN_COMMAND_ELSE)
                  + compare_numbers(verbs, file, [each for each in constants if each.name in of_verbs], KOTLIN_VERB_ELSE))

    def test_jni_functions(self):
        externals = kotlin_externals(*self.source(f"{KOTLIN}/Native.kt"))
        self.assertTrue(externals)
        self.none(compare_jni(externals, jni_functions(*self.source(JNI)), f"{KOTLIN}/Native.kt", JNI))

    def test_swift_words_and_positions(self):
        words = SwiftWords(*self.source(f"{SWIFT}/RustCore/RustSpeech.swift"), *self.source(f"{SWIFT}/CoreTypes.swift"))
        positions = swift_cases(*self.source(f"{SWIFT}/Speech/MathVocabulary.swift"), "MathScriptPosition")
        self.none(compare_enums(self.headers.enum("MMLWord"), words.declaration, str)
                  + compare_enums(self.headers.enum("MMLScriptPosition"), positions, camel))

    def test_swift_composes_every_phrase(self):
        # Swift takes the values from the header, but its `default` would join the parts of a phrase it has no case for.
        file, text = self.source(f"{SWIFT}/RustCore/RustSpeech.swift")
        reader = Reader(file, text)
        self.none([f"{file}: has no `case {member.name}:`, declared at {CORE_HEADER}:{member.line}. Add one to `compose`."
                   for member in self.headers.enums["MMLPhrase"].members if not reader.places(f"case {member.name} :")])

    def test_nothing_else_declares_native_functions(self):
        """The copies are all in the files read above."""
        for folder, pattern, wanted, only in (
            (DOTNET, "*.cs", r"\[\s*(?:DllImport|LibraryImport)\b", f"{DOTNET}/Native.cs"),
            (ANDROID, "**/*.kt", r"\bexternal\s+fun\b", f"{KOTLIN}/Native.kt"),
            (ANDROID, "**/*.c", r"\bJava_\w", JNI),
        ):
            files = [path.relative_to(ROOT).as_posix() for path in sorted((ROOT / folder).glob(pattern))
                     if re.search(wanted, path.read_text(encoding="utf-8"))]
            self.assertEqual(files, [only], f"scripts/tests/test_header_mirrors.py reads {only} alone")


if __name__ == "__main__":
    unittest.main()
