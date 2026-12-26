using MathMotif;
using static MathMotif.Tests.Support;

namespace MathMotif.Tests;

/// <summary>
/// Trees built from nodes, one at each bound on a formula and on a tree that an app builds, and one past
/// it. Every binding builds the same trees from the same fixture.
/// </summary>
public sealed class SharedTreeTests
{
    [Test]
    public void SharedTrees()
    {
        string[] lines = File.ReadAllLines(Fixture("tests/fixtures/ExternalFixtures/layout/shared-trees.tsv"));
        Check.Equal(15, lines.Length);
        int layouts = 0, refusals = 0;
        foreach (string line in lines)
        {
            string[] fields = line.Split('\t');
            Check.Equal(12, fields.Length);
            string id = fields[0];
            string Repeated(int text, int count) => string.Concat(Enumerable.Repeat(fields[text], int.Parse(fields[count])));
            var attributes = fields[9] == "-" ? null : new Dictionary<string, string> { [fields[9]] = Repeated(10, 11) };
            // One leaf, listed as often as the case says.
            var leaf = new MathMLNode(fields[6], attributes, text: Repeated(7, 8));
            var body = new MathMLNode(fields[4], children: Enumerable.Repeat(leaf, int.Parse(fields[5])).ToArray());
            for (int level = int.Parse(fields[3]); level > 0; level--) body = new MathMLNode("mrow", children: new[] { body });
            var root = new MathMLNode("math", children: new[] { body });
            string outcome;
            try
            {
                using var layout = new MathLayout(root, Style());
                layouts++;
                outcome = "layout";
            }
            catch (MathLayoutException.InvalidMarkup) { refusals++; outcome = "invalid"; }
            catch (MathLayoutException.LimitExceeded) { refusals++; outcome = "limit"; }
            catch (MathLayoutException.Unsupported) { refusals++; outcome = "unsupported"; }
            Check.Equal(fields[1], outcome, id);
            if (fields[2] != "-") Check.Equal(fields[2], root.AccessibilityDescription, id);
        }
        Check.Equal(7, layouts);
        Check.Equal(8, refusals);
        Console.WriteLine($"Shared tree fixture: {layouts} layouts, {refusals} typed refusals");
    }
}
