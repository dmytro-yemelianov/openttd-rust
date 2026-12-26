#!/usr/bin/env python3
"""Tests for tools/port/cpp_index.py (no C++ tree needed)."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import cpp_index as ci  # noqa: E402

CPP = """\
static const int TABLE[] = {
	1, 2,
};

uint Declared(int a);

uint ApplyIt(Foundation f, Slope &s)
{
	if (x) {
		return Other(s);
	}
}

/* static */ void Town::Grow(int a,
		int b)
{
	Random();
}

inline int OneLine(int a) { return a; }

class Thing {
	void Inside() { }
};
"""


class CppIndex(unittest.TestCase):
    def test_functions_and_their_lines(self):
        self.assertEqual(ci.functions(CPP), [("ApplyIt", 7, 12), ("Town::Grow", 14, 18), ("OneLine", 20, 20)])

    def test_a_citation_of_a_missing_function_is_reported_with_the_right_file(self):
        rows = [["clear_cmd.cpp", "DrawTile_Clear", "1", "9", "0"]]
        bad = ci.bad_citations(rows, {("landscape.cpp", "DrawTile_Clear"): ["a.rs:3"], ("clear_cmd.cpp", "DrawTile_Clear"): ["b.rs:1"]})
        self.assertEqual(bad, ["a.rs:3: no function DrawTile_Clear in landscape.cpp; it is in clear_cmd.cpp"])

    def test_cited_and_checked_are_counted_apart(self):
        rows = [["a.cpp", "F", "1", "10", "0"], ["a.cpp", "G", "11", "20", "0"]]
        text = ci.render(rows, {("a.cpp", "F"): ["r.rs:1"]}, {})
        self.assertIn("| all | 2 | 20 | 1 | 0 |", text)


if __name__ == "__main__":
    unittest.main()
