package com.vocaro.mathmotif

import android.graphics.Canvas
import android.graphics.RectF
import java.lang.ref.Reference
import java.util.Collections
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * A laid-out formula. Immutable and thread-safe: lay out off the main thread, draw anywhere.
 *
 * It is one row unless the markup forces a line break or a host width or `math maxwidth` requires
 * one. Its box covers everything it draws, and each row's box everything that row draws, as laid out.
 * A canvas moves each glyph onto its pixel grid, so a host that clips to a box allows two device pixels
 * around it.
 *
 * Lengths are in the units of the style's font size, and y grows downward, as on a canvas.
 * doc/user-guide.md#contracts compares this with the other bindings, and has lifetimes and errors.
 *
 * Lays out `root`, usually a `math` element (whose `display="block"` also selects display style).
 * Throws [MathLayoutException.Unsupported] for elements outside presentation MathML's common subset.
 *
 * Rows are no wider than `maximumWidth`, and the first no wider than `firstRowMaximumWidth`: the
 * space left on the text line where an inline formula starts. Lines break where the markup forces
 * them (`linebreak="newline"`, whatever the width) and otherwise at operators, at relations sooner
 * than sums and at sums sooner than products (MathML 3, 3.1.7). Only a unit that cannot break makes
 * a row wider: see [widestUnbreakableWidth]. A top-level `math`'s valid `maxwidth` can further narrow
 * either host width, never enlarge it. Percentages and unitless multiples use the finite host
 * `maximumWidth` as reference; absolute and font-relative lengths also work with an unbounded host.
 */
class MathLayout @JvmOverloads @Throws(MathLayoutException::class) constructor(
    root: MathMLNode,
    style: MathStyle,
    maximumWidth: Float = Float.POSITIVE_INFINITY,
    firstRowMaximumWidth: Float? = null,
) {
    /** The width of the formula. */
    val width: Float

    /** Its height above the first row's baseline. */
    val ascent: Float

    /** Its height below the first row's baseline, down through the last row. */
    val descent: Float

    /**
     * The lines of the formula, top to bottom. One, unless the markup forces a break or a host width
     * or `math maxwidth` requires one.
     */
    val rows: List<Row>

    /** How far the math axis is above the baseline, at the style's font size (the MATH table's AxisHeight). */
    val axisHeight: Float

    /**
     * The width of the widest unit that cannot break: the narrowest `maximumWidth` at which no row
     * overflows. When it is more than the `maximumWidth` given, a row is wider than that, and a host
     * scales the formula. Tables, fractions, radicals and enclosures count as they were laid out:
     * wrapped as far as the width given asked, and where a row overflows all the same, as far as they
     * go, so that a formula laid out again at this width fits it. A smaller authored `maxwidth` must
     * also be removed or enlarged for that retry; this report does not override it.
     */
    val widestUnbreakableWidth: Float

    /**
     * One line of a formula. A row retains its drawing resources independently of its parent layout.
     *
     * @property originX The left end of this row's baseline, from the layout's baseline origin.
     * @property originY The same, downward: positive for a row below the first.
     * @property width The row's own box: `width` wide, `ascent` above and `descent` below its baseline.
     * @property elements Where the row draws the marked elements, those with an `id` or an `href`, in
     * document order: what a host needs to follow a click on a link (MathML 3, 6.4.4), or to put an
     * assistive technology's cursor round a part of the formula. An element has a place on each line
     * it is on: on each row it breaks over, and on each line of a part that wraps, as a numerator or a
     * table cell may. An operator that is repeated where a line breaks (`linebreakstyle="duplicate"`)
     * has both of its places. An element that the row does not draw has none: one on another row, in
     * an `mphantom`, not the selected child of its `maction`, or a space without a background.
     */
    class Row internal constructor(
        val originX: Float,
        val originY: Float,
        val width: Float,
        val ascent: Float,
        val descent: Float,
        private val items: List<Drawing.Item>,
        val elements: List<Element>,
    ) {
        /**
         * Draws this row alone: what a host does to put an inline formula's rows on consecutive text
         * lines. The row's baseline starts at (`x`, `y`).
         */
        fun draw(canvas: Canvas, x: Float, y: Float) {
            val saved = canvas.save()
            try {
                canvas.translate(x, y)
                for (item in items) item.draw(canvas)
            } finally {
                canvas.restoreToCount(saved)
            }
        }
    }

    /**
     * Where a row draws a marked element: one with an `id` or an `href`.
     *
     * @property id The element's `id`; `null` when it has none, or an empty one.
     * @property href The element's `href`, as the markup has it (`xlink:href` is read as `href`);
     * `null` when it has none, or an empty one.
     */
    class Element internal constructor(val id: String?, val href: String?, private val box: RectF) {
        /**
         * The element's box from the left end of its row's baseline, y downward, as a row is from the
         * layout's: the box it was laid out in, made larger to cover what it draws. A copy, which the
         * host may change.
         */
        val frame: RectF get() = RectF(box)
    }

    init {
        // A font that the core cannot read is as one that is not there.
        val fonts = style.font?.let(Fonts::with) ?: Fonts.with(null) ?: throw MathLayoutException.InvalidMarkup("font")
        val images = LinkedHashMap<String, MathImage>()
        val bytes = Tree.handed(root) { tree ->
            if (!Native.treeIsWhole(tree)) throw MathLayoutException.LimitExceeded()
            style.imageProvider?.let { provider ->
                for (source in Native.treeSources(tree).orEmpty()) provider.image(source)?.let { images[source] = it }
            }
            // Five numbers for each image, as the JNI layer's `layout` says.
            val numbers = DoubleArray(5 * images.size)
            images.values.forEachIndexed { index, image ->
                numbers[5 * index] = image.logicalSize.width.toDouble()
                numbers[5 * index + 1] = image.logicalSize.height.toDouble()
                numbers[5 * index + 2] = when (image.stretchDirection) {
                    MathImageStretchDirection.HORIZONTAL -> 1.0
                    MathImageStretchDirection.VERTICAL -> 2.0
                    null -> 0.0
                }
                numbers[5 * index + 3] = image.italicCorrection?.toDouble() ?: Double.NaN
                numbers[5 * index + 4] = image.topAccentAttachment?.toDouble() ?: Double.NaN
            }
            Native.layout(
                tree, fonts.pointer, style.fontSize.toDouble(), style.color, style.isDisplay, true, style.mathDeviceScale?.toDouble() ?: 0.0,
                images.keys.toTypedArray(), numbers, maximumWidth.toDouble(), firstRowMaximumWidth?.toDouble() ?: Double.NaN,
            )
        }
        val input = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)
        width = input.double.toFloat()
        ascent = input.double.toFloat()
        descent = input.double.toFloat()
        axisHeight = input.double.toFloat()
        widestUnbreakableWidth = input.double.toFloat()
        rows = Collections.unmodifiableList(Drawing(input, fonts, images).rows())
        // The core's fonts are in use until here.
        Reference.reachabilityFence(fonts)
    }

    /**
     * Draws every row at its origin from (`x`, `y`), the left end of the first row's baseline unless
     * that row is indented.
     */
    fun draw(canvas: Canvas, x: Float, y: Float) {
        for (row in rows) row.draw(canvas, x + row.originX, y + row.originY)
    }
}
