#!/usr/bin/env python3
"""Writes edits.json: the edits, and expectations computed without any unlaxer parser.

The text, acceptance, AST and reparsed ranges come from the reference reader below. The mode,
the reused ranges, the number of dropped subtrees and failure offsets are handwritten.
"""
import json
import re
from pathlib import Path

TRIVIA = re.compile(r"(?:[ \t\n\r\x0b\x0c]|//[^\r\n]*|/\*.*?\*/)*", re.S)
NAME = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
TEXT = re.compile(r"'(?:\\.|[^'\\])*'", re.S)


class Reader:
    def __init__(self, text):
        self.text = text

    def trivia(self, at):
        return TRIVIA.match(self.text, at).end()

    def literal(self, at, value):
        return self.trivia(at + len(value)) if self.text.startswith(value, at) else None

    def token(self, at, pattern):
        match = pattern.match(self.text, at)
        return (match.group(), self.trivia(match.end())) if match else None

    def statements(self, at):
        found = []
        while (one := self.statement(at)) is not None:
            found.append(one[0])
            at = one[1]
        return found, at

    def statement(self, start):
        at = self.trivia(start)
        if (inside := self.literal(at, "{")) is not None:
            body, end = self.statements(inside)
            closed = self.literal(end, "}")
            if closed is not None:
                return node("Block", start, closed, body=body), closed
            return node("Open", start, inside, mark="{"), inside
        if (name := self.token(at, NAME)) is None:
            return None
        if (after := self.literal(name[1], "=")) is not None:
            value = self.token(after, TEXT)
            end = value and self.literal(value[1], ";")
            if end is not None:
                return node("Assign", start, end, name=name[0], value=value[0][1:-1]), end
        end = self.literal(name[1], ";")
        return None if end is None else (node("Call", start, end, name=name[0]), end)

    def script(self):
        found, end = self.statements(self.trivia(0))
        if end != len(self.text):
            return None
        return node("Script", 0, end, statements=found)


def node(kind, start, end, **fields):
    return {"type": kind, "span": [start, end], "fields": fields}


def complement(spans, length):
    result, start = [], 0
    for first, last in spans + [[length, length]]:
        if start < first:
            result.append([start, first])
        start = max(start, last)
    return result


class Document:
    def __init__(self, identity, grammar="Script"):
        self.value = {"id": identity, "grammar": grammar, "steps": []}
        self.text = ""

    def step(self, identity, operation, mode, reused, invalidated, diagnostic, **extra):
        ast = Reader(self.text).script()
        assert (ast is None) == (diagnostic is not None), (identity, ast)
        self.value["steps"].append({"id": identity, "op": operation, **extra, "expected": {
            "text": self.text, "mode": mode, "reused": reused,
            "reparsed": complement(reused, len(self.text)), "invalidated": invalidated,
            "ast": ast, "diagnostic": diagnostic}})

    def parse(self, identity, text, mode="initial", reused=(), invalidated=0, diagnostic=None):
        self.text = text
        self.step(identity, "parse", mode, list(reused), invalidated, diagnostic, text=text)

    def edit(self, identity, edits, mode="incremental", reused=(), invalidated=0, diagnostic=None):
        """Edits are (the text to find, its replacement), or (start, end, replacement)."""
        points = []
        for edit in edits:
            if len(edit) == 2:
                assert self.text.count(edit[0]) == 1, (identity, edit, self.text)
                start = self.text.index(edit[0])
                edit = (start, start + len(edit[0]), edit[1])
            points.append(edit)
        for start, end, replacement in sorted(points, reverse=True):
            self.text = self.text[:start] + replacement + self.text[end:]
        self.step(identity, "edit", mode, list(reused), invalidated, diagnostic, edits=points)

    def rejected(self, identity, edits):
        self.value["steps"].append({"id": identity, "op": "edit", "edits": edits,
                                    "expected": {"text": self.text, "rejected": True}})

    def invalidate(self, identity):
        self.step(identity, "invalidate", "initial", [], 0, None)


def documents():
    one = Document("statements")
    one.rejected("no-document", [(0, 0, "a;")])
    one.parse("initial", "a;\r\nbb = '😀';\r\n{ c; d = 'x'; }\r\n/* note */ e;\n{ f; // tail\n}\ng = 'y';\nh;\n")
    one.edit("replace-non-bmp", [("😀", "👨‍👩‍👧 x")],
             reused=[[21, 49], [49, 52], [52, 67], [67, 76], [76, 79]], invalidated=2)
    one.edit("insert-at-start", [(0, 0, "x;\r\n")],
             reused=[[4, 8], [8, 25], [25, 53], [53, 56], [56, 71], [71, 80], [80, 83]])
    one.edit("delete-at-end", [("h;\n", "")],
             reused=[[0, 4], [4, 8], [8, 25], [25, 53], [53, 56], [56, 71]], invalidated=2)
    # The block itself is dropped, but not the statements in it.
    one.edit("crlf-to-lf", [("\r\n{", "\n{")],
             reused=[[0, 4], [4, 8], [26, 29], [29, 38], [52, 55], [55, 70], [70, 79]], invalidated=2)
    one.edit("several-edits", [("e;", "ee = '/*';"), ("bb", "b")],
             reused=[[25, 28], [28, 37], [62, 77], [77, 86]], invalidated=5)
    one.edit("nested", [("c;", "c; cc;")],
             reused=[[0, 4], [4, 8], [32, 41], [55, 66], [66, 81], [81, 90]], invalidated=3)
    one.edit("no-edit", [], reused=[[0, 4], [4, 8], [8, 23], [23, 55], [55, 66], [66, 81], [81, 90]])
    one.rejected("outside", [(0, 1000, "")])
    one.rejected("overlapping", [(0, 3, ""), (2, 4, "")])
    one.parse("whole-text", one.text.replace("tail", "end"), "incremental",
              [[0, 4], [4, 8], [8, 23], [23, 55], [55, 66], [80, 89]], 2)
    one.invalidate("state-changed")
    one.edit("delete-everything", [(0, len(one.text), "")], invalidated=11)

    two = Document("dependencies")
    two.parse("initial", "a;{bbbb;cccc;ddddddddd;eeeeeeeee;ffffffff;")
    # The brace ends at 3, but the abandoned block attempt examined everything after it.
    two.edit("close-block", [(len(two.text), len(two.text), "}")],
             reused=[[0, 2], [3, 8], [8, 13], [13, 23], [23, 33]], invalidated=2)
    two.edit("reopen-block", [("}", "")],
             reused=[[0, 2], [3, 8], [8, 13], [13, 23], [23, 33]], invalidated=2)
    two.edit("open-comment", [(33, 33, "/*")], "failure", invalidated=2, diagnostic=33)
    two.edit("edit-while-failing", [("a;", "aa;")], "failure", invalidated=1, diagnostic=34)
    # The statement before the comment looked for its end.
    two.edit("close-comment", [(38, 38, "*/")],
             reused=[[0, 3], [4, 9], [9, 14], [14, 24]], invalidated=3)
    two.edit("remove-separator", [("cccc;", "cccc=")], "failure",
             invalidated=4, diagnostic=9)
    two.edit("restore-separator", [("cccc=", "cccc;")],
             reused=[[14, 24], [24, 40], [40, 47]], invalidated=3)

    three = Document("unbounded", "Longest")
    three.parse("initial", "a; b = 'x';", "unknown-dependency")
    three.edit("edit", [("x", "y")], "unknown-dependency")
    three.edit("failure", [("= ", "")], "unknown-dependency", diagnostic=3)
    return [one.value, two.value, three.value]


if __name__ == "__main__":
    target = Path(__file__).with_name("edits.json")
    target.write_text(json.dumps(documents(), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
