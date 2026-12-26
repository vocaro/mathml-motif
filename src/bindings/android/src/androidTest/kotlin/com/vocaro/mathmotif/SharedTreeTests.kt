package com.vocaro.mathmotif

import java.util.Collections
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

/**
 * Trees built from nodes, one at each bound on a formula and on a tree that an app builds, and one past
 * it. Every binding builds the same trees from the same fixture.
 */
class SharedTreeTests {
    @Test
    fun sharedTrees() {
        val lines = Support.asset("shared-trees.tsv").toString(Charsets.UTF_8).lineSequence().filter { it.isNotEmpty() }.toList()
        assertEquals(15, lines.size)
        var layouts = 0
        var refusals = 0
        for (line in lines) {
            val fields = line.split('\t')
            assertEquals(12, fields.size)
            val id = fields[0]
            val attributes = if (fields[9] == "-") emptyMap() else mapOf(fields[9] to fields[10].repeat(fields[11].toInt()))
            // One leaf, listed as often as the case says.
            val leaf = MathMLNode(fields[6], attributes, text = fields[7].repeat(fields[8].toInt()))
            var body = MathMLNode(fields[4], children = Collections.nCopies(fields[5].toInt(), leaf))
            repeat(fields[3].toInt()) { body = MathMLNode("mrow", children = listOf(body)) }
            val root = MathMLNode("math", children = listOf(body))
            val outcome = try {
                MathLayout(root, Support.style())
                layouts++
                "layout"
            } catch (failure: MathLayoutException) {
                refusals++
                when (failure) {
                    is MathLayoutException.InvalidMarkup -> "invalid"
                    is MathLayoutException.LimitExceeded -> "limit"
                    is MathLayoutException.Unsupported -> "unsupported"
                }
            }
            assertEquals(id, fields[1], outcome)
            if (fields[2] != "-") assertEquals(id, fields[2], root.accessibilityDescription(Locale.ENGLISH).text)
        }
        assertEquals(7, layouts)
        assertEquals(8, refusals)
        println("Shared tree fixture: $layouts layouts, $refusals typed refusals")
    }
}
