package com.vocaro.mathmotif

import java.lang.ref.Reference
import java.util.Collections

/**
 * A spoken reading of a formula and the language it is written in.
 *
 * @property language Actual selected BCP 47 vocabulary tag, including a supported region, script or
 * variant. Unsupported locales use the base language or a whole-reading English fallback ("en").
 * Literal author text may use a different language; it is never translated.
 */
data class MathReading(val text: String, val language: String) {
    companion object {
        /** The built-in base languages, as BCP 47 tags. See [supportedLocales] for variants. */
        @JvmStatic
        val languages: List<String> = Collections.unmodifiableList(listOf("en", "fr", "de", "es", "it"))

        /** All built-in language and variant tags. */
        @JvmStatic
        val supportedLocales: List<String>
            get() = MathVocabularyCatalog.standard.languages
    }
}

/** The four corners of an `mmultiscripts` base, independent of reading order. */
enum class MathScriptPosition { RIGHT_SUBSCRIPT, RIGHT_SUPERSCRIPT, LEFT_SUBSCRIPT, LEFT_SUPERSCRIPT }

/**
 * The phrases a vocabulary composes: the parts that each is given, already read, then what `number`
 * and `flag` are. They are zero and false for the others. A part is empty where the formula leaves it
 * out or the bounds do.
 */
enum class MathPhrase {
    /** Any number of parts to join, such as a row's. Leave empty ones out. */
    JOIN,

    /** The accent's word and its base. `flag`: the word goes before the base. */
    ACCENT,

    /** `number`: the column, which may be negative. */
    COLUMN,

    /** The alignment's word. `number`: which it is, from 0 for [MathWord.ALIGNMENT_LEFT]. */
    ALIGNMENT,

    /** The radicand and the index's ordinal. */
    ORDINAL_ROOT,

    /** The numerator and the denominator. `flag`: both are single tokens. */
    FRACTION,
    SQUARED,
    CUBED,

    /** The base. `number`: how many primes. */
    PRIMED,

    /** The base and the exponent. `flag`: the exponent is a single token. */
    POWER,

    /** The base and the script. */
    SUBSCRIPTED,

    /** The radicand. `flag`: it is more than a single token, so say where it ends. */
    SQUARE_ROOT,
    CUBE_ROOT,

    /** The radicand and the index. */
    ROOT,

    /** The base and the script. */
    UNDER,
    OVER,

    /** The base, the lower limit and the upper limit. */
    LIMITS,

    /** The script. `number`: a [MathScriptPosition], by its place among them. `flag`: it is a single token. */
    SCRIPT,

    /** `number`: how many rows. */
    TABLE,

    /** `number`: which row of a table or stack, from 1. */
    ROW,

    /** `number`: how many rows of digits. */
    STACK,

    /** The carries or borrows over a row, joined. */
    CARRIES,

    /** The carry. */
    CROSSED_OUT,

    /** `number`: how many rows of working. */
    LONG_DIVISION,
    DIVISOR,
    DIVIDEND,
    RESULT,
}

/** The words a vocabulary has one by one. */
enum class MathWord {
    // The symbols.
    PLUS, MINUS, PLUS_OR_MINUS, MINUS_OR_PLUS, TIMES, DIVIDED_BY, SLASH, EQUALS, NOT_EQUAL, LESS,
    GREATER, LESS_OR_EQUAL, GREATER_OR_EQUAL, APPROXIMATELY, EQUIVALENT, SIMILAR, PROPORTIONAL,
    RIGHT_ARROW, LEFT_ARROW, IMPLIES, IF_AND_ONLY_IF, ELEMENT, NOT_ELEMENT, SUBSET, SUBSET_OR_EQUAL,
    UNION, INTERSECTION, SUM, PRODUCT, INTEGRAL, CONTOUR_INTEGRAL, PARTIAL, NABLA, SQUARE_ROOT, PRIME,
    DOUBLE_PRIME, FACTORIAL, PERCENT, DEGREES, INFINITY, OPEN_PAREN, CLOSE_PAREN, OPEN_BRACKET,
    CLOSE_BRACKET, OPEN_BRACE, CLOSE_BRACE, VERTICAL_BAR, DOUBLE_VERTICAL_BAR, OPEN_ANGLE, CLOSE_ANGLE,
    ELLIPSIS, FOR_ALL, EXISTS, NOT, AND, OR,

    // Accents, over or under a base.
    ACCENT_HAT, ACCENT_TILDE, ACCENT_BAR, ACCENT_UNDERBAR, ACCENT_DOT, ACCENT_DOUBLE_DOT, ACCENT_VECTOR,
    ACCENT_CHECK, ACCENT_BREVE, ACCENT_OVERBRACE, ACCENT_UNDERBRACE,

    // Zero to nine.
    DIGIT0, DIGIT1, DIGIT2, DIGIT3, DIGIT4, DIGIT5, DIGIT6, DIGIT7, DIGIT8, DIGIT9,

    // The characters of a number.
    POINT, COMMA, SPACE, COLON, SEMICOLON,

    // Elementary math: introductions to a column and to the alignment, an `msline` as wide as its stack, and a row of carries.
    COLUMN, ALIGNMENT, FULL_WIDTH, CARRIES_OR_BORROWS,

    // The alignments of a stack.
    ALIGNMENT_LEFT, ALIGNMENT_CENTER, ALIGNMENT_RIGHT, ALIGNMENT_DECIMAL_POINT,

    // Where a carry stands.
    LOCATION_WEST, LOCATION_NORTH_WEST, LOCATION_NORTH, LOCATION_NORTH_EAST, LOCATION_EAST,
    LOCATION_SOUTH_EAST, LOCATION_SOUTH, LOCATION_SOUTH_WEST,

    // How a carry strikes out its digit.
    STRIKE_UPWARD_DIAGONAL, STRIKE_DOWNWARD_DIAGONAL, STRIKE_VERTICAL, STRIKE_HORIZONTAL,

    // The notations of a long division, by `longdivstyle`.
    FRAME_LEFT_TOP, FRAME_STACKED_RIGHT_RIGHT, FRAME_MEDIUM_STACKED_RIGHT_RIGHT,
    FRAME_SHORT_STACKED_RIGHT_RIGHT, FRAME_RIGHT_TOP, FRAME_LEFT_SLASH_RIGHT, FRAME_LEFT_PAREN_RIGHT,
    FRAME_COLON_RIGHT_EQUALS_RIGHT, FRAME_STACKED_LEFT_LEFT, FRAME_STACKED_LEFT_LINE_TOP,

    // The end of a stack, an `msline`, a column or row with nothing in it, and the end of a long division.
    END_STACK, LINE, BLANK, END_LONG_DIVISION,
}

/**
 * One language's way of reading a formula aloud. The speaker walks the tree and hands each
 * construct's spoken parts to [compose], so every language puts its own words in its own order: "x
 * squared" is "x au carré", "x vector" is "vecteur x". Nothing here is optional: a language that
 * lacked a word would otherwise borrow another's in the middle of a reading.
 * doc/user-guide.md#custom-vocabularies says what a vocabulary must supply.
 */
interface MathVocabulary {
    /** BCP 47 tag of the language: a language, and perhaps a script, a region and variants. */
    val language: String

    /** Every [MathWord]. A vocabulary with one missing or empty is left out of a catalog. */
    val words: Map<MathWord, String>

    /** The accents, of [MathWord.ACCENT_HAT] through [MathWord.ACCENT_UNDERBRACE], that are said before their base. */
    val accentsBefore: Set<MathWord>
        get() = emptySet()

    /** Ordinals for the roots of indices: "4" to "fourth". An index without one is read by [MathPhrase.ROOT]. */
    val ordinalRoots: Map<String, String>
        get() = emptyMap()

    /**
     * Composes a phrase of parts that are already read, as long in proportion as they are. Any thread
     * may call it, and several at once. It must not read the formula again or translate author text.
     */
    fun compose(phrase: MathPhrase, parts: List<String>, number: Long, flag: Boolean): String
}

/** Inherits complete vocabulary and composition rules from an explicit base. */
open class MathRegionalVocabulary(
    final override val language: String,
    private val base: MathVocabulary,
    words: Map<MathWord, String> = emptyMap(),
    accentsBefore: Set<MathWord> = base.accentsBefore,
    ordinalRoots: Map<String, String> = base.ordinalRoots,
) : MathVocabulary {
    override val words: Map<MathWord, String> = Collections.unmodifiableMap(base.words + words)
    override val accentsBefore: Set<MathWord> = Collections.unmodifiableSet(accentsBefore.toSet())
    override val ordinalRoots: Map<String, String> = Collections.unmodifiableMap(ordinalRoots.toMap())

    override fun compose(phrase: MathPhrase, parts: List<String>, number: Long, flag: Boolean): String =
        base.compose(phrase, parts, number, flag)
}

/** A complete built-in vocabulary, selected by its exact supported tag. */
class MathBuiltInVocabulary(override val language: String) : MathVocabulary {
    private val data = requireNotNull(Native.builtinVocabulary(language)) { "Unknown built-in vocabulary: $language" }
    override val words: Map<MathWord, String> = Collections.unmodifiableMap(MathWord.entries.associateWith { data[it.ordinal] })
    override val accentsBefore: Set<MathWord> = Collections.unmodifiableSet(MathWord.entries
        .subList(MathWord.ACCENT_HAT.ordinal, MathWord.ACCENT_UNDERBRACE.ordinal + 1)
        .filterIndexed { bit, _ -> data[MathWord.entries.size].toInt() and (1 shl bit) != 0 }.toSet())
    override val ordinalRoots: Map<String, String> = Collections.unmodifiableMap(
        data.drop(MathWord.entries.size + 1).chunked(2).associate { it[0] to it[1] },
    )
    override fun compose(phrase: MathPhrase, parts: List<String>, number: Long, flag: Boolean): String =
        Native.builtinCompose(language, phrase.ordinal, parts.toTypedArray(), number, flag)
}

/**
 * Immutable, per-call vocabulary selection. Custom entries precede the built-ins; the first complete
 * entry for a canonical tag wins. There is no mutable process-wide registration. Vocabularies are
 * trusted code: keep generated output bounded by the spoken operands.
 *
 * Invalid tags and incomplete vocabularies are ignored, allowing selection to fall back before the
 * tree is read. Tags support language, optional script and region, and BCP 47 variants. Extensions
 * are voice preferences, not independent vocabularies; they are stripped from requested locales.
 */
class MathVocabularyCatalog(vocabularies: List<MathVocabulary>) {
    /** The core's catalog, freed after this object is. Zero for the built-in vocabularies alone. */
    internal val pointer: Long

    /** Actual voice tags of the selectable complete vocabularies, in registration order. */
    val languages: List<String>

    init {
        val all = MathWord.entries
        val accents = all.subList(MathWord.ACCENT_HAT.ordinal, MathWord.ACCENT_UNDERBRACE.ordinal + 1)
        pointer = if (vocabularies.isEmpty()) 0 else Native.catalogNew(
            Array<Any>(vocabularies.size) { vocabularies[it] },
            Array(vocabularies.size) { vocabularies[it].language },
            Array(vocabularies.size * all.size) { vocabularies[it / all.size].words[all[it % all.size]] ?: "" },
            IntArray(vocabularies.size) { index ->
                // Bit 0 for the first accent, bit 1 for the next.
                accents.foldIndexed(0) { bit, bits, accent -> if (accent in vocabularies[index].accentsBefore) bits or (1 shl bit) else bits }
            },
            Array(vocabularies.size) { index -> vocabularies[index].ordinalRoots.flatMap { listOf(it.key, it.value) }.toTypedArray() },
        )
        val catalog = pointer
        if (catalog != 0L) Native.own(this) { Native.catalogFree(catalog) }
        languages = Collections.unmodifiableList(Native.languages(catalog)?.asList() ?: emptyList())
    }

    companion object {
        /** The built-in vocabularies alone. */
        @JvmStatic
        val standard = MathVocabularyCatalog(emptyList())
    }
}

internal object MathSpeech {
    fun read(node: MathMLNode, locale: String, vocabularies: MathVocabularyCatalog): MathReading {
        val reading = Tree.handed(node) { Native.read(it, locale, vocabularies.pointer) }
        // The core's catalog is in use until here.
        Reference.reachabilityFence(vocabularies)
        return if (reading == null) MathReading("", "en") else MathReading(reading[0], reading[1])
    }
}
