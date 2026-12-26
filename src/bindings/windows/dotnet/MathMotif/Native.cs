using System;
using System.Runtime.InteropServices;
using System.Text;

namespace MathMotif;

// The core's C interface (src/capi/include/math_motif.h) and the Windows additions to it
// (src/bindings/windows/native/include/math_motif_windows.h), as the one native library exports them. A C bool is
// a byte, an enum a 32-bit integer and a size_t a nuint.

internal enum MMLStatus : int
{
    Ok,
    Unsupported,
    LimitExceeded,
    InvalidMarkup,
    InvalidArgument,
    Internal,
}

// Opaque: only ever pointed to.
internal struct MMLNode { }
internal struct MMLTree { }
internal struct MMLText { }
internal struct MMLFace { }
internal struct MMLFonts { }
internal struct MMLLayout { }
internal struct MMLCatalog { }
internal struct MMLWFonts { }

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLString
{
    public byte* Data;
    public nuint Length;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLRect
{
    public double X, Y, Width, Height;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLFontData
{
    public byte* Bytes;
    public nuint Length;
    public delegate* unmanaged<void*, void> Release;
    public delegate* unmanaged<void*, ushort, MMLRect*, byte> Ink;
    public void* Context;
    public delegate* unmanaged<void*, ushort, void*, delegate* unmanaged<void*, void*, nuint, void>, byte> Outline;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLVariation
{
    public uint Tag;
    public double Value;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLFallback
{
    public void* Context;
    public delegate* unmanaged<void*, uint, MMLFace*> FaceFor;
    public delegate* unmanaged<void*, MMLString, byte, byte, MMLFace*> FaceNamed;
    public delegate* unmanaged<void*, void> Release;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLImage
{
    public MMLString Source;
    public double Width;
    public double Height;
    public uint Stretch;
    public double ItalicCorrection;
    public double TopAccentAttachment;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLColor
{
    public double Red, Green, Blue, Alpha;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLStyle
{
    public double FontSize;
    public MMLColor Color;
    public byte Display;
    public byte ScriptForms;
    public double DeviceScale;
    public MMLImage* Images;
    public nuint ImageCount;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLMetrics
{
    public double Width, Ascent, Descent, AxisHeight, WidestUnbreakableWidth;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLPoint
{
    public double X, Y;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLRow
{
    public MMLPoint Origin;
    public double Width, Ascent, Descent;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLElement
{
    public MMLString Id;
    public MMLString Href;
    public MMLRect Frame;
}

[StructLayout(LayoutKind.Sequential)]
internal struct MMLOrdinal
{
    public MMLString Index;
    public MMLString Name;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLVocabulary
{
    public MMLString Language;
    public MMLString* Words;
    public uint AccentsBefore;
    public MMLOrdinal* Ordinals;
    public nuint OrdinalCount;
    public void* Context;
    public delegate* unmanaged<void*, int, MMLString*, nuint, long, byte, MMLText*, void> Compose;
    public delegate* unmanaged<void*, void> Release;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct MMLWPicture
{
    public MMLString Source;
    public byte* Pixels;
    public uint Width;
    public uint Height;
    public uint Stride;
    public byte IsMask;
}

internal static unsafe class Native
{
    private const string Library = "math_motif_windows";

    /// <summary>The version of the C interface that these declarations are written for: the header's MML_ABI_VERSION.</summary>
    private const uint InterfaceVersion = 3;

    /// <summary>
    /// Runs once, before the first of these functions is called. With a library of another interface that
    /// call, and every later one, throws a <see cref="TypeInitializationException"/> with the reason in it,
    /// so no structure of the wrong layout is read.
    /// </summary>
    static Native() => CheckInterface(mml_abi_version());

    private static void CheckInterface(uint version)
    {
        if (version == InterfaceVersion) return;
        throw new InvalidOperationException(
            $"The loaded {Library} library has version {version} of its C interface, and this MathMotif assembly needs version {InterfaceVersion}. "
            + "Use the assembly and the library of one release.");
    }

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern uint mml_abi_version();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLString mml_text_string(MMLText* text);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_text_append(MMLText* text, MMLString addition);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_text_free(MMLText* text);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLStatus mml_node_parse(byte* data, nuint length, MMLNode** result, MMLText** detail);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLStatus mml_node_parse_latex(byte* data, nuint length, MMLNode** result, MMLText** detail);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_node_free(MMLNode* node);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLString mml_node_name(MMLNode* node);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLString mml_node_text(MMLNode* node);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint mml_node_child_token_text_offsets_utf16(MMLNode* token, long* offsets, nuint count);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_node_each_attribute(MMLNode* node, void* context, delegate* unmanaged<void*, MMLString, MMLString, void> visit);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint mml_node_child_count(MMLNode* node);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLNode* mml_node_child(MMLNode* node, nuint index);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLTree* mml_tree_new();

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_tree_free(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern byte mml_tree_open(MMLTree* tree, MMLString name);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_tree_set_attribute(MMLTree* tree, MMLString name, MMLString value);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_tree_set_text(MMLTree* tree, MMLString text);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_tree_set_token_text_offset_utf16(MMLTree* tree, long offset);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern byte mml_tree_wants_child(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_tree_close(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLNode* mml_tree_node(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern byte mml_tree_is_whole(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint mml_tree_source_count(MMLTree* tree);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLString mml_tree_source(MMLTree* tree, nuint index);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLFace* mml_face_new(MMLFontData data, uint index, MMLVariation* variations, nuint variationCount);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_face_release(MMLFace* face);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLFonts* mml_fonts_new(MMLFace** faces, nuint count, MMLFallback* fallback);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_fonts_free(MMLFonts* fonts);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLImage mml_image(MMLString source, double width, double height);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLStyle mml_style(double fontSize);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLStatus mml_layout_new(
        MMLNode* node, MMLFonts* fonts, MMLStyle* style, double maximumWidth, double firstRowMaximumWidth, MMLLayout** result, MMLText** detail);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_layout_free(MMLLayout* layout);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLMetrics mml_layout_metrics(MMLLayout* layout);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint mml_layout_row_count(MMLLayout* layout);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLRow mml_layout_row(MMLLayout* layout, nuint index);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLElement* mml_layout_elements(MMLLayout* layout, nuint index, nuint* count);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLCatalog* mml_catalog_new(MMLVocabulary* vocabularies, nuint count);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    [return: MarshalAs(UnmanagedType.I1)]
    public static extern bool mml_builtin_words(MMLString language, MMLString* words, uint* accentsBefore);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLOrdinal mml_builtin_ordinal(MMLString language, nuint index);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLText* mml_builtin_compose(MMLString language, uint phrase, MMLString* parts, nuint count, long number, byte flag);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mml_catalog_free(MMLCatalog* catalog);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint mml_catalog_language_count(MMLCatalog* catalog);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLString mml_catalog_language(MMLCatalog* catalog, nuint index);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLText* mml_node_read(MMLNode* node, MMLString locale, MMLCatalog* catalog, MMLText** language);

    // Only the Windows build of the library has these.

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLWFonts* mmlw_fonts_new(MMLString name, MMLVariation* variations, nuint variationCount);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLWFonts* mmlw_fonts_new_from_file(MMLString path, uint index, MMLVariation* variations, nuint variationCount);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern void mmlw_fonts_free(MMLWFonts* fonts);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLFonts* mmlw_fonts_core(MMLWFonts* fonts);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern MMLStatus mmlw_node_parse(byte* data, nuint length, MMLNode** result, MMLText** detail);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern int mmlw_layout_draw_row(
        MMLLayout* layout, MMLWFonts* fonts, nuint index, void* renderTarget, float x, float y, MMLWPicture* pictures, nuint pictureCount);

    [DllImport(Library, CallingConvention = CallingConvention.Cdecl)]
    public static extern int mmlw_layout_render(
        MMLLayout* layout, MMLWFonts* fonts, uint width, uint height, float x, float y, float scale, MMLColor background,
        MMLWPicture* pictures, nuint pictureCount, byte* pixels);

    /// <summary>The exception for a status, with the detail the core gave.</summary>
    public static MathLayoutException Failure(MMLStatus status, string? detail) => status switch
    {
        MMLStatus.Unsupported => new MathLayoutException.Unsupported(detail ?? ""),
        MMLStatus.LimitExceeded => new MathLayoutException.LimitExceeded(),
        MMLStatus.InvalidMarkup => new MathLayoutException.InvalidMarkup(detail ?? ""),
        _ => new MathLayoutException.InvalidMarkup("internal error"),
    };

    /// <summary>The text, which the core owns.</summary>
    public static string Read(MMLString text) =>
        text.Length == 0 || text.Data == null ? "" : Encoding.UTF8.GetString(text.Data, checked((int)text.Length));

    /// <summary>The text's string, and frees it. Empty for none.</summary>
    public static string Take(MMLText* text)
    {
        if (text == null) return "";
        try
        {
            return Read(mml_text_string(text));
        }
        finally
        {
            mml_text_free(text);
        }
    }

    /// <summary>The exception for a status and the detail the core left, which this frees.</summary>
    public static MathLayoutException Failure(MMLStatus status, MMLText* detail) => Failure(status, detail == null ? null : Take(detail));
}

/// <summary>
/// UTF-8 for the native side, in memory that lasts until this is disposed: the strings that a call
/// needs all at once.
/// </summary>
internal sealed unsafe class Arena : IDisposable
{
    private readonly System.Collections.Generic.List<IntPtr> blocks = new();

    public MMLString Add(string text)
    {
        int length = Encoding.UTF8.GetByteCount(text);
        // At least one byte, so that a pointer is never NULL.
        byte* data = (byte*)System.Runtime.InteropServices.NativeMemory.Alloc((nuint)Math.Max(length, 1));
        blocks.Add((IntPtr)data);
        Encoding.UTF8.GetBytes(text, new Span<byte>(data, length));
        return new MMLString { Data = data, Length = (nuint)length };
    }

    /// <summary>Room for `count` of `T`, zeroed.</summary>
    public T* Allocate<T>(int count) where T : unmanaged
    {
        T* block = (T*)NativeMemory.AllocZeroed((nuint)Math.Max(count, 1), (nuint)sizeof(T));
        blocks.Add((IntPtr)block);
        return block;
    }

    public void Dispose()
    {
        foreach (IntPtr block in blocks) NativeMemory.Free((void*)block);
        blocks.Clear();
    }
}

/// <summary>
/// One string at a time as UTF-8, in a buffer that moves nowhere and is reused: the core copies what
/// it is given, so the tree's many strings need no memory each.
/// </summary>
internal sealed unsafe class Scratch
{
    private byte[] buffer = GC.AllocateArray<byte>(256, pinned: true);

    public MMLString Encode(string text)
    {
        int length = Encoding.UTF8.GetByteCount(text);
        if (length > buffer.Length) buffer = GC.AllocateArray<byte>(Math.Max(length, 2 * buffer.Length), pinned: true);
        Encoding.UTF8.GetBytes(text, buffer);
        return new MMLString { Data = (byte*)System.Runtime.CompilerServices.Unsafe.AsPointer(ref buffer[0]), Length = (nuint)length };
    }
}
