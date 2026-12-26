package com.vocaro.mathmotif

import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.util.Locale

private val xmlOpening = "<?xml".toByteArray(Charsets.US_ASCII)
private val encodingDeclaration = Regex("""encoding\s*=\s*["']([^"']*)["']""")

/**
 * Transcodes legacy XML encodings with the Android SDK before passing the markup on. A core that decodes
 * them, or a build without a MathML parser, has the bytes as they are.
 */
internal fun markupInUnicode(data: ByteArray): ByteArray {
    if (Native.hasEncodings || !(Native.hasMathMLParser || Native.hasPlatformParser)) return data
    if (data.size > MathLimits.MARKUP_BYTES || data.size < xmlOpening.size || !xmlOpening.indices.all { data[it] == xmlOpening[it] }) return data
    val end = (0 until data.size - 1).firstOrNull { data[it] == '?'.code.toByte() && data[it + 1] == '>'.code.toByte() } ?: return data
    val declaration = String(data, 0, end, Charsets.ISO_8859_1)
    val name = encodingDeclaration.find(declaration)?.groupValues?.get(1) ?: return data
    if (name.lowercase(Locale.ROOT).startsWith("utf")) return data
    val text = try {
        val decoder = Charset.forName(name).newDecoder()
        decoder.onMalformedInput(CodingErrorAction.REPORT).onUnmappableCharacter(CodingErrorAction.REPORT)
        decoder.decode(ByteBuffer.wrap(data)).toString()
    } catch (_: IllegalArgumentException) {
        throw MathLayoutException.InvalidMarkup("encoding")
    } catch (_: CharacterCodingException) {
        throw MathLayoutException.InvalidMarkup("encoding")
    }
    // The declaration was read as ASCII, so in this encoding it must say the same.
    if (!text.startsWith("<?xml")) throw MathLayoutException.InvalidMarkup("encoding")
    // A byte order mark goes before what the declaration says.
    return byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + text.toByteArray(Charsets.UTF_8)
}
