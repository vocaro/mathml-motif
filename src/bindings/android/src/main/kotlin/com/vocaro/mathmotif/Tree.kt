package com.vocaro.mathmotif

import java.nio.ByteBuffer
import java.nio.ByteOrder

/** A tree on its way to the core and back. */
internal object Tree {
    private const val OPEN: Byte = 1

    /** An element that is being handed over, with how many of its children were offered. */
    private class Frame(val node: MathMLNode) {
        var next = 0
    }

    /**
     * Calls `body` with `root` as the core has it: an `MMLTree`, which holds what the core draws and
     * reads of `root`, within the core's bounds on what is handed over. It is freed after the call.
     */
    inline fun <Result> handed(root: MathMLNode, body: (Long) -> Result): Result {
        val tree = Native.treeNew()
        try {
            hand(root, tree)
            return body(tree)
        } finally {
            Native.treeFree(tree)
        }
    }

    /**
     * Hands `root` over to `tree`. The core says of each element whether it has a use for it and for
     * its children, so a tree in which one list of children is under many parents costs no more than
     * the core's bounds. It is walked without recursing, for a tree deeper than the calling thread has
     * stack for.
     */
    fun hand(root: MathMLNode, tree: Long) {
        // Whether the core now has `node` open, with what it has apart from its children.
        fun open(node: MathMLNode): Boolean {
            if (!Native.treeOpen(tree, node.name)) return false
            if (node.attributes.isNotEmpty() || node.text.isNotEmpty()) {
                val attributes = ArrayList<String>(2 * node.attributes.size)
                for ((name, value) in node.attributes) {
                    attributes.add(name)
                    attributes.add(value)
                }
                Native.treeFill(tree, attributes.toTypedArray(), node.text)
            }
            node.tokenTextOffset?.let { Native.treeSetTokenTextOffset(tree, it.toLong()) }
            return true
        }

        val frames = ArrayList<Frame>()
        if (open(root)) frames.add(Frame(root))
        while (frames.isNotEmpty()) {
            val last = frames[frames.lastIndex]
            if (last.next < last.node.children.size && Native.treeWantsChild(tree)) {
                val child = last.node.children[last.next++]
                if (open(child)) frames.add(Frame(child))
            } else {
                Native.treeClose(tree)
                frames.removeAt(frames.lastIndex)
            }
        }
    }

    /**
     * A tree that the parser made, whose depth it bounds, from the one array it crosses in: each element
     * opens with its name, its attributes, its text and where it stands in its token's text, in UTF-16
     * units, and closes after its children. Text is UTF-8 after its length in bytes, and numbers are
     * little-endian. `put_tree` in the JNI layer is the other end.
     */
    fun decode(bytes: ByteArray): MathMLNode {
        class Open(val name: String, val attributes: Map<String, String>, val text: String, val offset: Long) {
            val children = ArrayList<MathMLNode>()
        }

        val input = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        fun string(): String {
            val length = input.int
            val text = String(bytes, input.position(), length, Charsets.UTF_8)
            input.position(input.position() + length)
            return text
        }

        val open = ArrayList<Open>()
        while (input.hasRemaining()) {
            if (input.get() == OPEN) {
                val name = string()
                val count = input.int
                val attributes = LinkedHashMap<String, String>()
                repeat(count) {
                    val attribute = string()
                    attributes[attribute] = string()
                }
                val text = string()
                open.add(Open(name, attributes, text, input.long))
            } else {
                val done = open.removeAt(open.lastIndex)
                val node = MathMLNode(done.name, done.attributes, done.children, done.text, if (done.offset >= 0) done.offset.toInt() else null)
                if (open.isEmpty()) return node
                open[open.lastIndex].children.add(node)
            }
        }
        throw MathLayoutException.InvalidMarkup("internal error")
    }
}
