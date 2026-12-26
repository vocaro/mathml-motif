using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;

namespace MathMotif;

/// <summary>
/// A tree as it crosses to the core and back. Both directions walk it without recursing, for a tree
/// deeper than the calling thread has stack for.
/// </summary>
/// <remarks>
/// Handed over, it is the core's own <c>MMLTree</c>, which this owns: what the core draws and reads of
/// an app's tree, within the core's bounds on what is handed over.
/// </remarks>
internal sealed unsafe class Tree : IDisposable
{
    private MMLTree* tree;

    private Tree(MMLTree* tree) => this.tree = tree;

    /// <summary>The tree, for the core to lay out or read. It is the core's until this is disposed of.</summary>
    public MMLNode* Root => Native.mml_tree_node(tree);

    /// <summary>Whether all of it that matters is here: false when it is past the bounds on what is handed over.</summary>
    public bool IsWhole => Native.mml_tree_is_whole(tree) != 0;

    /// <summary>The <c>src</c>s of its <c>mglyph</c>s, each once, in the markup's order.</summary>
    public IReadOnlyList<string> Sources
    {
        get
        {
            var sources = new List<string>();
            nuint count = Native.mml_tree_source_count(tree);
            for (nuint index = 0; index < count; index++) sources.Add(Native.Read(Native.mml_tree_source(tree, index)));
            return sources;
        }
    }

    public void Dispose()
    {
        Native.mml_tree_free(tree);
        tree = null;
    }

    /// <summary>
    /// Hands <paramref name="source"/> over. The core says of each element whether it has a use for it
    /// and for its children, so a tree in which one list of children is under many parents costs no more
    /// than the core's bounds.
    /// </summary>
    public static Tree From(MathMLNode source)
    {
        MMLTree* tree = Native.mml_tree_new();
        if (tree == null) throw new MathLayoutException.InvalidMarkup("internal error");
        var result = new Tree(tree);
        var names = new Scratch();
        var values = new Scratch();

        // Whether the core now has `node` open, with what it has apart from its children.
        bool Open(MathMLNode node)
        {
            if (Native.mml_tree_open(tree, names.Encode(node.Name)) == 0) return false;
            foreach (KeyValuePair<string, string> attribute in node.Attributes)
            {
                Native.mml_tree_set_attribute(tree, names.Encode(attribute.Key), values.Encode(attribute.Value));
            }
            if (node.Text.Length > 0) Native.mml_tree_set_text(tree, names.Encode(node.Text));
            if (node.TokenTextOffset is int offset) Native.mml_tree_set_token_text_offset_utf16(tree, offset);
            return true;
        }

        try
        {
            // The elements that are open, each with how many of its children were offered.
            var frames = new List<(MathMLNode Node, int Next)>();
            if (Open(source)) frames.Add((source, 0));
            while (frames.Count > 0)
            {
                (MathMLNode node, int next) = frames[^1];
                if (next < node.Children.Count && Native.mml_tree_wants_child(tree) != 0)
                {
                    frames[^1] = (node, next + 1);
                    MathMLNode child = node.Children[next];
                    if (Open(child)) frames.Add((child, 0));
                }
                else
                {
                    Native.mml_tree_close(tree);
                    frames.RemoveAt(frames.Count - 1);
                }
            }
            return result;
        }
        catch
        {
            result.Dispose();
            throw;
        }
    }

    private sealed class Pending
    {
        public MMLNode* Node;
        public string Name = "";
        public Dictionary<string, string> Attributes = new();
        public string Text = "";
        public long Offset;
        public readonly List<MathMLNode> Children = new();
        public nuint Next;

        /// <summary>Where each child stands in the text, in UTF-16 units, or -1.</summary>
        public long[] Offsets = Array.Empty<long>();
    }

    [UnmanagedCallersOnly]
    private static void Visit(void* context, MMLString name, MMLString value)
    {
        try
        {
            var attributes = (Dictionary<string, string>)GCHandle.FromIntPtr((IntPtr)context).Target!;
            attributes[Native.Read(name)] = Native.Read(value);
        }
        catch
        {
            // Nothing may cross back into the core.
        }
    }

    /// <summary>
    /// What <paramref name="node"/> has. It stands at <paramref name="offset"/> in its token's text, in
    /// UTF-16 units, or at none if that is negative.
    /// </summary>
    private static Pending Begin(MMLNode* node, long offset)
    {
        var attributes = new Dictionary<string, string>();
        GCHandle handle = GCHandle.Alloc(attributes);
        try
        {
            Native.mml_node_each_attribute(node, (void*)GCHandle.ToIntPtr(handle), &Visit);
        }
        finally
        {
            handle.Free();
        }
        var offsets = new long[checked((int)Native.mml_node_child_count(node))];
        fixed (long* first = offsets)
        {
            if (Native.mml_node_child_token_text_offsets_utf16(node, first, (nuint)offsets.Length) != (nuint)offsets.Length)
            {
                throw new MathLayoutException.InvalidMarkup("internal error");
            }
        }
        return new Pending
        {
            Node = node,
            Name = Native.Read(Native.mml_node_name(node)),
            Attributes = attributes,
            Text = Native.Read(Native.mml_node_text(node)),
            Offset = offset,
            Offsets = offsets,
        };
    }

    /// <summary>A tree that the parser made, whose depth it bounds.</summary>
    public static MathMLNode Decode(MMLNode* root)
    {
        var open = new List<Pending> { Begin(root, -1) };
        while (true)
        {
            Pending last = open[^1];
            if (last.Next < (nuint)last.Offsets.Length)
            {
                long place = last.Offsets[last.Next];
                MMLNode* child = Native.mml_node_child(last.Node, last.Next++);
                if (child == null) throw new MathLayoutException.InvalidMarkup("internal error");
                open.Add(Begin(child, place));
                continue;
            }
            open.RemoveAt(open.Count - 1);
            int? offset = last.Offset >= 0 ? checked((int)last.Offset) : null;
            var node = new MathMLNode(last.Name, last.Attributes, last.Children, last.Text, offset);
            if (open.Count == 0) return node;
            open[^1].Children.Add(node);
        }
    }
}
