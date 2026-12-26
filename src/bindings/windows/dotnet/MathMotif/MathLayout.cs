using System;
using System.Collections.Generic;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Threading;

namespace MathMotif;

/// <summary>The core's layout, freed with this.</summary>
internal sealed unsafe class LayoutHandle : SafeHandle
{
    public LayoutHandle() : base(IntPtr.Zero, true)
    {
    }

    public override bool IsInvalid => handle == IntPtr.Zero;

    public MMLLayout* Pointer => (MMLLayout*)handle;

    protected override bool ReleaseHandle()
    {
        Native.mml_layout_free((MMLLayout*)handle);
        return true;
    }
}

/// <summary>
/// A laid-out formula. Immutable and thread-safe: lay out off the UI thread, draw anywhere.
/// </summary>
/// <remarks>
/// It is one row unless the markup forces a line break or a host width or <c>math maxwidth</c>
/// requires one. Its box covers everything it draws, and each row's box everything that row draws, as
/// laid out. Direct2D may move a glyph onto its pixel grid, so a host that clips to a box allows two
/// device pixels around it.
///
/// Lengths are in the units of the style's font size, and y grows downward, as in Direct2D.
/// doc/user-guide.md#contracts compares this with the other bindings, and has lifetimes and errors.
///
/// The layout keeps the core's layout and its fonts, because drawing is done there: dispose it when it
/// is no longer drawn. Nothing else needs disposing.
/// </remarks>
public sealed unsafe class MathLayout : IDisposable
{
    private readonly LayoutHandle layout = new();
    private readonly Fonts fonts;
    private readonly KeyValuePair<string, MathImage>[] images;
    private int disposed;

    /// <summary>The width of the formula.</summary>
    public float Width { get; }

    /// <summary>Its height above the first row's baseline.</summary>
    public float Ascent { get; }

    /// <summary>Its height below the first row's baseline, down through the last row.</summary>
    public float Descent { get; }

    /// <summary>How far the math axis is above the baseline, at the style's font size (the MATH table's AxisHeight).</summary>
    public float AxisHeight { get; }

    /// <summary>
    /// The width of the widest unit that cannot break: the narrowest <c>maximumWidth</c> at which no
    /// row overflows. When it is more than the <c>maximumWidth</c> given, a row is wider than that, and
    /// a host scales the formula. Tables, fractions, radicals and enclosures count as they were laid
    /// out: wrapped as far as the width given asked, and where a row overflows all the same, as far as
    /// they go, so that a formula laid out again at this width fits it. A smaller authored
    /// <c>maxwidth</c> must also be removed or enlarged for that retry; this report does not override it.
    /// </summary>
    public float WidestUnbreakableWidth { get; }

    /// <summary>
    /// The lines of the formula, top to bottom. One, unless the markup forces a break or a host width or
    /// <c>math maxwidth</c> requires one.
    /// </summary>
    public IReadOnlyList<Row> Rows { get; }

    /// <summary>Where a row draws a marked element: one with an <c>id</c> or an <c>href</c>.</summary>
    /// <param name="Id">The element's <c>id</c>; <c>null</c> when it has none, or an empty one.</param>
    /// <param name="Href">
    /// The element's <c>href</c>, as the markup has it (<c>xlink:href</c> is read as <c>href</c>);
    /// <c>null</c> when it has none, or an empty one.
    /// </param>
    /// <param name="Frame">
    /// The element's box from the left end of its row's baseline, y downward, as a row is from the
    /// layout's: the box it was laid out in, made larger to cover what it draws.
    /// </param>
    public readonly record struct Element(string? Id, string? Href, RectangleF Frame);

    /// <summary>
    /// One line of a formula. Metrics and elements remain valid after disposal of the owner; drawing requires it to be open.
    /// </summary>
    public sealed class Row
    {
        private readonly MathLayout owner;
        private readonly int index;

        internal Row(MathLayout owner, int index, float originX, float originY, float width, float ascent, float descent, IReadOnlyList<Element> elements)
        {
            this.owner = owner;
            this.index = index;
            OriginX = originX;
            OriginY = originY;
            Width = width;
            Ascent = ascent;
            Descent = descent;
            Elements = elements;
        }

        /// <summary>The left end of this row's baseline, from the layout's baseline origin.</summary>
        public float OriginX { get; }

        /// <summary>The same, downward: positive for a row below the first.</summary>
        public float OriginY { get; }

        /// <summary>The row's own box: this wide, <see cref="Ascent"/> above and <see cref="Descent"/> below its baseline.</summary>
        public float Width { get; }

        public float Ascent { get; }

        public float Descent { get; }

        /// <summary>
        /// Where the row draws the marked elements, those with an <c>id</c> or an <c>href</c>, in
        /// document order: what a host needs to follow a click on a link (MathML 3, 6.4.4), or to put
        /// an assistive technology's cursor round a part of the formula.
        /// </summary>
        /// <remarks>
        /// An element has a place on each line it is on: on each row it breaks over, and on each line of
        /// a part that wraps, as a numerator or a table cell may. An operator that is repeated where a
        /// line breaks (<c>linebreakstyle="duplicate"</c>) has both of its places. An element that the
        /// row does not draw has none: one on another row, in an <c>mphantom</c>, not the selected child
        /// of its <c>maction</c>, or a space without a background.
        /// </remarks>
        public IReadOnlyList<Element> Elements { get; }

        /// <summary>
        /// Draws this row alone, into an <c>ID2D1RenderTarget</c>, between its <c>BeginDraw</c> and
        /// <c>EndDraw</c>: what a host does to put an inline formula's rows on consecutive text lines.
        /// The row's baseline starts at (<paramref name="x"/>, <paramref name="y"/>). The target's
        /// transform and other state are as they were afterward.
        /// </summary>
        /// <exception cref="PlatformNotSupportedException">The platform is not Windows.</exception>
        /// <exception cref="System.Runtime.InteropServices.COMException">Direct2D or DirectWrite failed.</exception>
        public void Draw(IntPtr renderTarget, float x, float y) => owner.DrawRow(index, renderTarget, x, y);
    }

    /// <summary>
    /// Lays out <paramref name="root"/>, usually a <c>math</c> element (whose <c>display="block"</c>
    /// also selects display style).
    /// </summary>
    /// <remarks>
    /// Rows are no wider than <paramref name="maximumWidth"/>, and the first no wider than
    /// <paramref name="firstRowMaximumWidth"/>: the space left on the text line where an inline formula
    /// starts. Lines break where the markup forces them (<c>linebreak="newline"</c>, whatever the
    /// width) and otherwise at operators, at relations sooner than sums and at sums sooner than
    /// products (MathML 3, 3.1.7). Only a unit that cannot break makes a row wider: see
    /// <see cref="WidestUnbreakableWidth"/>. A top-level <c>math</c>'s valid <c>maxwidth</c> can further
    /// narrow either host width, never enlarge it. Percentages and unitless multiples use the finite
    /// host <paramref name="maximumWidth"/> as reference; absolute and font-relative lengths also work
    /// with an unbounded host.
    /// </remarks>
    /// <exception cref="MathLayoutException.Unsupported">An element outside presentation MathML's common subset.</exception>
    /// <exception cref="MathLayoutException">The markup cannot be laid out.</exception>
    /// <exception cref="PlatformNotSupportedException">Without Windows, the style has no <see cref="MathStyle.FontFile"/>.</exception>
    public MathLayout(MathMLNode root, MathStyle style, float maximumWidth = float.PositiveInfinity, float? firstRowMaximumWidth = null)
    {
        ArgumentNullException.ThrowIfNull(root);
        ArgumentNullException.ThrowIfNull(style);
        // A font that the core cannot read is as one that is not there.
        fonts = Fonts.With(style) ?? throw new MathLayoutException.InvalidMarkup("font");
        using Tree tree = Tree.From(root);
        if (!tree.IsWhole) throw new MathLayoutException.LimitExceeded();

        var resolved = new List<KeyValuePair<string, MathImage>>();
        if (style.ImageProvider is MathImageProvider provider)
        {
            foreach (string source in tree.Sources)
            {
                if (provider(source) is MathImage image) resolved.Add(new(source, image));
            }
        }
        images = resolved.ToArray();

        using var arena = new Arena();
        MMLImage* sizes = arena.Allocate<MMLImage>(images.Length);
        for (int index = 0; index < images.Length; index++)
        {
            MathImage image = images[index].Value;
            sizes[index] = Native.mml_image(arena.Add(images[index].Key), image.LogicalSize.Width, image.LogicalSize.Height);
            sizes[index].Stretch = image.StretchDirection switch
            {
                MathImageStretchDirection.Horizontal => 1u,
                MathImageStretchDirection.Vertical => 2u,
                _ => 0u,
            };
            sizes[index].ItalicCorrection = image.ItalicCorrection ?? double.NaN;
            sizes[index].TopAccentAttachment = image.TopAccentAttachment ?? double.NaN;
        }
        MMLStyle native = Native.mml_style(style.FontSize);
        native.Color = new MMLColor { Red = style.Color.Red, Green = style.Color.Green, Blue = style.Color.Blue, Alpha = style.Color.Alpha };
        native.Display = style.IsDisplay ? (byte)1 : (byte)0;
        native.ScriptForms = 1;
        native.DeviceScale = style.MathDeviceScale ?? 0.0;
        native.Images = sizes;
        native.ImageCount = (nuint)images.Length;

        MMLLayout* made = null;
        MMLText* detail = null;
        MMLStatus status = Native.mml_layout_new(
            tree.Root, fonts.Core, &native, maximumWidth, firstRowMaximumWidth ?? double.NaN, &made, &detail);
        GC.KeepAlive(fonts);
        if (made == null)
        {
            throw Native.Failure(status, detail);
        }
        Native.mml_text_free(detail);
        Marshal.InitHandle(layout, (IntPtr)made);

        MMLMetrics metrics = Native.mml_layout_metrics(made);
        Width = (float)metrics.Width;
        Ascent = (float)metrics.Ascent;
        Descent = (float)metrics.Descent;
        AxisHeight = (float)metrics.AxisHeight;
        WidestUnbreakableWidth = (float)metrics.WidestUnbreakableWidth;
        int count = checked((int)Native.mml_layout_row_count(made));
        var rows = new Row[count];
        for (int index = 0; index < count; index++)
        {
            MMLRow row = Native.mml_layout_row(made, (nuint)index);
            nuint marked = 0;
            MMLElement* placed = Native.mml_layout_elements(made, (nuint)index, &marked);
            var elements = new Element[checked((int)marked)];
            for (int element = 0; element < elements.Length; element++)
            {
                // The core has an empty text for an attribute the element does not have.
                string id = Native.Read(placed[element].Id), href = Native.Read(placed[element].Href);
                MMLRect frame = placed[element].Frame;
                elements[element] = new Element(id.Length == 0 ? null : id, href.Length == 0 ? null : href,
                    new RectangleF((float)frame.X, (float)(0.0 - (frame.Y + frame.Height)), (float)frame.Width, (float)frame.Height));
            }
            // The core's y is up; this one's is down.
            rows[index] = new Row(this, index, (float)row.Origin.X, (float)(0.0 - row.Origin.Y), (float)row.Width, (float)row.Ascent, (float)row.Descent,
                Array.AsReadOnly(elements));
        }
        Rows = Array.AsReadOnly(rows);
    }

    /// <summary>
    /// Draws every row at its origin from (<paramref name="x"/>, <paramref name="y"/>), the left end of
    /// the first row's baseline unless that row is indented, into an <c>ID2D1RenderTarget</c> between
    /// its <c>BeginDraw</c> and <c>EndDraw</c>.
    /// </summary>
    /// <exception cref="PlatformNotSupportedException">The platform is not Windows.</exception>
    /// <exception cref="System.Runtime.InteropServices.COMException">Direct2D or DirectWrite failed.</exception>
    public void Draw(IntPtr renderTarget, float x, float y)
    {
        ThrowIfDisposed();
        RequireWindows();
        bool isHeld = false;
        layout.DangerousAddRef(ref isHeld);
        try
        {
            using var pictures = new Pictures(images);
            for (int index = 0; index < Rows.Count; index++)
            {
                Row row = Rows[index];
                int result = Native.mmlw_layout_draw_row(layout.Pointer, fonts.Windows, (nuint)index, (void*)renderTarget,
                    x + row.OriginX, y + row.OriginY, pictures.Pointer, pictures.Count);
                Marshal.ThrowExceptionForHR(result);
            }
        }
        finally
        {
            if (isHeld) layout.DangerousRelease();
            GC.KeepAlive(fonts);
        }
    }

    /// <summary>
    /// Draws the formula into pixels, for a host without a render target: <paramref name="height"/> rows
    /// of <paramref name="width"/> pixels from the top, four bytes each, blue, green, red and alpha, with
    /// the colors multiplied by the alpha. The first row's baseline starts at (<paramref name="x"/>,
    /// <paramref name="y"/>) in the layout's units, of which each is <paramref name="scale"/> pixels, over
    /// <paramref name="background"/>.
    /// </summary>
    /// <exception cref="PlatformNotSupportedException">The platform is not Windows.</exception>
    /// <exception cref="System.Runtime.InteropServices.COMException">Direct2D or DirectWrite failed.</exception>
    public byte[] Render(int width, int height, float x, float y, float scale, MathColor background)
    {
        ThrowIfDisposed();
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(width);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(height);
        RequireWindows();
        var pixels = new byte[checked(width * height * 4)];
        bool isHeld = false;
        layout.DangerousAddRef(ref isHeld);
        try
        {
            using var pictures = new Pictures(images);
            var color = new MMLColor { Red = background.Red, Green = background.Green, Blue = background.Blue, Alpha = background.Alpha };
            int result;
            fixed (byte* destination = pixels)
            {
                result = Native.mmlw_layout_render(
                    layout.Pointer, fonts.Windows, (uint)width, (uint)height, x, y, scale, color, pictures.Pointer, pictures.Count, destination);
            }
            Marshal.ThrowExceptionForHR(result);
        }
        finally
        {
            if (isHeld) layout.DangerousRelease();
            GC.KeepAlive(fonts);
        }
        return pixels;
    }

    public void Dispose()
    {
        if (Interlocked.Exchange(ref disposed, 1) == 0) layout.Dispose();
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(Volatile.Read(ref disposed) != 0, this);

    private static void RequireWindows()
    {
        if (!OperatingSystem.IsWindows()) throw new PlatformNotSupportedException("Drawing needs Direct2D, which only Windows has.");
    }

    private void DrawRow(int index, IntPtr renderTarget, float x, float y)
    {
        ThrowIfDisposed();
        RequireWindows();
        bool isHeld = false;
        layout.DangerousAddRef(ref isHeld);
        try
        {
            using var pictures = new Pictures(images);
            int result = Native.mmlw_layout_draw_row(layout.Pointer, fonts.Windows, (nuint)index, (void*)renderTarget, x, y, pictures.Pointer, pictures.Count);
            Marshal.ThrowExceptionForHR(result);
        }
        finally
        {
            if (isHeld) layout.DangerousRelease();
            GC.KeepAlive(fonts);
        }
    }

    /// <summary>The images of a layout as the library draws them: their pixels held where they are, for as long as this is.</summary>
    private sealed class Pictures : IDisposable
    {
        private readonly Arena arena = new();
        private readonly List<System.Buffers.MemoryHandle> pins = new();

        public MMLWPicture* Pointer { get; }

        public nuint Count { get; }

        public Pictures(KeyValuePair<string, MathImage>[] images)
        {
            Count = (nuint)images.Length;
            pins.EnsureCapacity(images.Length);
            try
            {
                Pointer = arena.Allocate<MMLWPicture>(images.Length);
                for (int index = 0; index < images.Length; index++)
                {
                    MathImage image = images[index].Value;
                    System.Buffers.MemoryHandle pin = image.DrawingPixels.Pin();
                    pins.Add(pin);
                    Pointer[index] = new MMLWPicture
                    {
                        Source = arena.Add(images[index].Key),
                        Pixels = (byte*)pin.Pointer,
                        Width = (uint)image.PixelWidth,
                        Height = (uint)image.PixelHeight,
                        Stride = (uint)image.Stride,
                        IsMask = image.IsMask ? (byte)1 : (byte)0,
                    };
                }
            }
            catch
            {
                Dispose();
                throw;
            }
        }

        public void Dispose()
        {
            foreach (System.Buffers.MemoryHandle pin in pins) pin.Dispose();
            arena.Dispose();
        }
    }
}
