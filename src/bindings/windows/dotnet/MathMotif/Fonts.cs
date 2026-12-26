using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Runtime.InteropServices;
using System.Text;

namespace MathMotif;

/// <summary>
/// The fonts a formula is laid out and drawn with: on Windows the library's <c>MMLWFonts</c>, which
/// has the math font and the fonts DirectWrite falls back to, and elsewhere the core's own, made of
/// one font file, so that tests run without Windows. A layout keeps them for as long as it is drawn.
/// </summary>
internal sealed unsafe class Fonts : SafeHandle
{
    private Fonts() : base(IntPtr.Zero, true)
    {
    }

    public override bool IsInvalid => handle == IntPtr.Zero;

    /// <summary>The fonts as the core's layout takes them.</summary>
    public MMLFonts* Core => OperatingSystem.IsWindows() ? Native.mmlw_fonts_core((MMLWFonts*)handle) : (MMLFonts*)handle;

    /// <summary>The fonts as the library's drawing takes them.</summary>
    public MMLWFonts* Windows => (MMLWFonts*)handle;

    protected override bool ReleaseHandle()
    {
        if (OperatingSystem.IsWindows()) Native.mmlw_fonts_free((MMLWFonts*)handle);
        else Native.mml_fonts_free((MMLFonts*)handle);
        return true;
    }

    private static readonly Dictionary<string, Fonts> Cache = new();

    /// <summary>
    /// The fonts for a style, kept for the next: the least that the platform needs to read a font file
    /// again is a few of them. <c>null</c> when no font can be had.
    /// </summary>
    public static Fonts? With(MathStyle style)
    {
        MMLVariation[] variations = Variations(style.FontVariations);
        string key = string.Join(
            "\0", style.FontName ?? "", style.FontFile ?? "", style.FontFaceIndex, string.Join(",", variations.Select(v => $"{v.Tag:x8}={v.Value:R}")));
        lock (Cache)
        {
            if (Cache.TryGetValue(key, out Fonts? known)) return known;
        }
        Fonts? made = Make(style, variations);
        if (made == null) return null;
        lock (Cache)
        {
            // Another thread may have been first; then these are freed once nothing uses them.
            if (Cache.TryGetValue(key, out Fonts? known)) return known;
            // The fonts that a layout still has stay alive without the cache.
            if (Cache.Count >= 16) Cache.Clear();
            Cache[key] = made;
            return made;
        }
    }

    /// <summary>
    /// The settings in the order of their tags, those that are not finite dropped. Of more than a face
    /// may have, the library takes the first.
    /// </summary>
    private static MMLVariation[] Variations(IReadOnlyDictionary<uint, float>? settings)
    {
        if (settings == null) return Array.Empty<MMLVariation>();
        return settings
            .Where(pair => float.IsFinite(pair.Value))
            .OrderBy(pair => pair.Key)
            .Select(pair => new MMLVariation { Tag = pair.Key, Value = pair.Value })
            .ToArray();
    }

    private static Fonts? Make(MathStyle style, MMLVariation[] variations)
    {
        if (style.FontFaceIndex < 0) return null;
        uint index = (uint)style.FontFaceIndex;
        using var arena = new Arena();
        fixed (MMLVariation* settings = variations)
        {
            nuint count = (nuint)variations.Length;
            if (OperatingSystem.IsWindows())
            {
                MMLWFonts* fonts = style.FontFile is string file
                    ? Native.mmlw_fonts_new_from_file(arena.Add(file), index, settings, count)
                    : Native.mmlw_fonts_new(arena.Add(style.FontName ?? ""), settings, count);
                return Wrap((IntPtr)fonts);
            }

            // Without Windows there is only a font file, which the core reads itself.
            if (style.FontFile is not string path) throw new PlatformNotSupportedException("Without Windows, a style needs a FontFile.");
            byte[] bytes;
            try
            {
                bytes = File.ReadAllBytes(path);
            }
            catch (Exception failure) when (failure is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException)
            {
                return null;
            }
            if (bytes.Length == 0) return null;
            fixed (byte* data = bytes)
            {
                // No release function: the core copies the bytes.
                MMLFace* face = Native.mml_face_new(new MMLFontData { Bytes = data, Length = (nuint)bytes.Length }, index, settings, count);
                if (face == null) return null;
                MMLFonts* fonts = Native.mml_fonts_new(&face, 1, null);
                // The fonts have their own reference.
                Native.mml_face_release(face);
                return Wrap((IntPtr)fonts);
            }
        }
    }

    private static Fonts? Wrap(IntPtr pointer)
    {
        if (pointer == IntPtr.Zero) return null;
        var fonts = new Fonts();
        fonts.SetHandle(pointer);
        return fonts;
    }
}
