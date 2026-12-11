#!/usr/bin/env python3
"""台帳の欠落・古い分類・corpus追加が成功扱いされないことを検査する。"""

import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "check-parity-ledger.py"
SPEC = importlib.util.spec_from_file_location("parity_ledger", SCRIPT)
ledger = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(ledger)


class ParityLedgerTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="parity-ledger-test-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        for directory in ledger.CORPUS_ROOTS:
            (self.root / directory).mkdir(parents=True, exist_ok=True)
        (self.root / "docs/contract.md").write_text("契約\n", encoding="utf-8")
        self.path = "spec-corpus/example/corpus.json"
        (self.root / self.path).parent.mkdir()
        self.write_corpus([{"cases": [{"javaCst": [], "cst": ["Root"]}]}])
        self.data = dict(
            schema_version=1, audited_on="2026-10-24", audited_revision="0" * 40,
            scope_notes=["テスト用"], issues={"767": {"state": "OPEN", "title": "CST"}},
            entries=[dict(id="cst", category="unresolved", title="CST", hosts="Java / Rust",
                          observation="root の有無", issues=[767], evidence=["docs/contract.md"])],
            corpora=[dict(path=self.path, fields={"javaCst": 1}, entries=["cst"])],
            test_markers=[],
        )

    def write_corpus(self, value):
        (self.root / self.path).write_text(json.dumps(value), encoding="utf-8")

    def errors(self):
        return "\n".join(ledger.validate(self.root, self.data))

    def run_check(self, *args):
        (self.root / ledger.LEDGER).write_text(json.dumps(self.data), encoding="utf-8")
        return subprocess.run([sys.executable, str(SCRIPT), "--root", str(self.root), *args],
                              capture_output=True, text=True, timeout=30)

    def test_real_repository_is_covered(self):
        data = json.loads((ledger.ROOT / ledger.LEDGER).read_text(encoding="utf-8"))
        self.assertEqual([], ledger.validate(ledger.ROOT, data))
        self.assertEqual((ledger.ROOT / ledger.DOCUMENT).read_text(encoding="utf-8"), ledger.render(data))

    def test_delete_one_corpus_registration_fails(self):
        self.data["corpora"].clear()
        result = self.run_check()
        self.assertNotEqual(0, result.returncode)
        self.assertIn("台帳にない host 別 corpus", result.stderr)

    def test_delete_referenced_entry_fails(self):
        self.data["entries"].clear()
        self.assertIn("台帳 ID の参照がない", self.errors())

    def test_new_nested_host_key_and_occurrence_require_review(self):
        self.write_corpus([{"cases": [{"javaCst": []}, {"javaCst": [], "nativeDiagnostic": 1}]}])
        self.assertIn("host 別 corpus のキー/出現数が不一致", self.errors())

    def test_removed_host_field_is_stale(self):
        self.write_corpus([{"cst": []}])
        self.assertIn("実在しない host 別 corpus", self.errors())

    def test_new_tsv_host_columns_are_detected(self):
        path = self.root / "conformance/extra.tsv"
        path.write_text("# fixture\n# id<TAB>Java matched<TAB>Rust matched\nx\t1\t0\n", encoding="utf-8")
        self.assertEqual({"Java matched": 1, "Rust matched": 1},
                         ledger.inventory(self.root)["conformance/extra.tsv"])
        self.assertIn("台帳にない host 別 corpus", self.errors())

    def test_host_words_in_values_are_not_fields(self):
        self.write_corpus([{"input": "javaCst", "mode": "javaStyle", "cases": [{"javaCst": []}]}])
        self.assertEqual("", self.errors())

    def test_headerless_jdk_comparison_is_detected(self):
        path = self.root / "spec-corpus/jdk21-legacy-delta.tsv"
        path.write_text("001C89\t001C89\t001C8A\tCYRILLIC CAPITAL LETTER TJE\n", encoding="utf-8")
        self.assertEqual({"javaLegacyFold": 1},
                         ledger.inventory(self.root)["spec-corpus/jdk21-legacy-delta.tsv"])
        self.assertIn("台帳にない host 別 corpus", self.errors())

    def write(self, relative, text):
        path = self.root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def test_json_lines_and_host_values_are_detected(self):
        self.write("conformance/extra/cases.jsonl",
                   '{"id": "a", "rustOffset": 1}\n\n{"id": "b", "host": "java", "hosts": ["rust", "x"]}\n')
        self.assertEqual({"host=java": 1, "hosts=rust": 1, "rustOffset": 1},
                         ledger.inventory(self.root)["conformance/extra/cases.jsonl"])
        self.write("conformance/bad.ndjson", '{"javaCst": 1}\n{"javaCst":\n')
        with self.assertRaises(ValueError):
            ledger.inventory(self.root)

    def test_other_table_headers_and_host_rows_are_detected(self):
        self.write("spec-corpus/x/measurement.tsv", "host\tcase\tjavaNanos\njava\ta\t1\nrust\ta\t2\nrust\tb\t3\n")
        self.write("conformance/x/space.tsv", "# prose without tabs\n# id rustOffset\nx\t1\n")
        self.write("docs/fixtures/x/cases.csv", "id,nativeMessage\nx,m\n")
        self.write("docs/fixtures/x/cases.yaml", "cases:\n  - id: x\n    javaCst: []\n    note: javaStyle\n")
        inventory = ledger.inventory(self.root)
        self.assertEqual({"host=java": 1, "host=rust": 2, "javaNanos": 1}, inventory["spec-corpus/x/measurement.tsv"])
        self.assertEqual({"rustOffset": 1}, inventory["conformance/x/space.tsv"])
        self.assertEqual({"nativeMessage": 1}, inventory["docs/fixtures/x/cases.csv"])
        self.assertEqual({"javaCst": 1}, inventory["docs/fixtures/x/cases.yaml"])

    def test_headerless_data_rows_are_not_headers(self):
        self.write("docs/fixtures/x/entries.tsv", "java-source\tjava\tJava21\t0.1.0\t2f2f\n")
        self.write("conformance/x/prose.tsv", "# Java -Xms64m; Rust rustc -O.\n# id\tvalue\nx\tjava-ast\n")
        self.assertEqual("", self.errors())

    def test_unconditional_skip_and_deviation_tables_require_registration(self):
        self.write("unlaxer-dsl/src/test/java/A.java",
                   "class A {\n//\t@Ignore\n  @Disabled(\"x\")\n  void a() {}\n"
                   "  static final Set<String> RUNTIME_SCOPE_IDS =\n      Set.of(\"a/b\", \"c\");\n"
                   "  static final Map<String, Deviation> DOCUMENTED_DEVIATIONS = Map.of(\"q\", new Deviation(\"o\", \"r\"));\n}\n")
        self.write("rust/x/tests/a.rs",
                   "#[test]\n#[ignore]\nfn a() {}\nconst DOCUMENTED_DEVIATIONS: [(&str, &str, &str); 0] = [];\n"
                   "const RUNTIME_SCOPE_IDS: [&str; 2] = [\"a\", \"b\"];\nfn b() { skipped_validate += 1; }\n")
        self.write("rust/target/debug/build/generated.rs", "#[ignore]\n")
        self.write("tiny-catalog/.git", "gitdir: elsewhere\n")
        self.write("tiny-catalog/src/test/java/B.java", "  @Disabled\n")
        self.assertEqual({
            "rust/x/tests/a.rs": {"countedSkip": 1, "disabled": 1, "runtimeScopeExclusion": 2},
            "unlaxer-dsl/src/test/java/A.java": {"disabled": 1, "documentedDeviation": 1, "runtimeScopeExclusion": 2},
        }, ledger.test_markers(self.root))
        self.assertIn("台帳にない テスト内の除外", self.errors())
        self.data["test_markers"] = [
            dict(path="rust/x/tests/a.rs", markers={"countedSkip": 1, "disabled": 1, "runtimeScopeExclusion": 2}, entries=["cst"]),
            dict(path="unlaxer-dsl/src/test/java/A.java",
                 markers={"disabled": 1, "documentedDeviation": 1, "runtimeScopeExclusion": 2}, entries=["cst"]),
        ]
        self.assertEqual("", self.errors())
        self.data["test_markers"][1]["entries"] = ["missing"]
        self.assertIn("台帳 ID の参照がない/不正", self.errors())
        self.data["test_markers"].pop()
        self.assertIn("台帳にない テスト内の除外", self.errors())

    def test_closed_issue_cannot_hide_remaining_work(self):
        self.data["issues"]["767"]["state"] = "CLOSED"
        for category in ("unresolved", "unsupported"):
            self.data["entries"][0]["category"] = category
            self.assertIn("OPEN の issue が必要", self.errors())
        self.data["entries"][0]["category"] = "contract"
        self.assertEqual("", self.errors())

    def test_unknown_issue_duplicate_ids_and_missing_evidence_fail(self):
        self.data["entries"].append(dict(self.data["entries"][0]))
        self.data["entries"][0]["issues"] = [999]
        self.data["entries"][0]["evidence"] = ["docs/missing.md"]
        errors = self.errors()
        for message in ("issue の記録がない", "台帳 ID が重複", "根拠ファイルがない"):
            self.assertIn(message, errors)

    def test_invalid_json_corpus_is_not_silently_ignored(self):
        (self.root / self.path).write_text('{"javaCst":', encoding="utf-8")
        result = self.run_check()
        self.assertNotEqual(0, result.returncode)
        self.assertIn("parity 台帳検査失敗", result.stderr)

    def test_document_drift_and_regeneration(self):
        result = self.run_check("--write-doc")
        self.assertEqual(0, result.returncode, result.stderr)
        (self.root / ledger.DOCUMENT).write_text("古い文書\n", encoding="utf-8")
        result = self.run_check()
        self.assertNotEqual(0, result.returncode)
        self.assertIn("Markdown と JSON が不一致", result.stderr)
        result = self.run_check("--write-doc")
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertEqual(0, self.run_check().returncode)

    def write_api_table(self, statuses):
        table = {"assessments": {f"a{i}": {"status": status} for i, status in enumerate(statuses)},
                 "apis": [{"id": f"org.example.Api{i}", "assessment": f"a{i}"} for i in range(len(statuses))]}
        (self.root / ledger.API_TABLE).write_text(json.dumps(table), encoding="utf-8")
        if any(entry["id"] == ledger.API_AUDIT_ID for entry in self.data["entries"]):
            return
        self.data["entries"].append(dict(
            id=ledger.API_AUDIT_ID, category="contract", title="API", hosts="Java / Rust", observation="表",
            issues=[767], evidence=["docs/contract.md"]))

    def test_contract_api_audit_rejects_missing_or_uncorroborated_apis(self):
        # 積み上げの merge で対応表が古い版に戻っても contract のまま通った事故の再発防止。
        self.write_api_table(["verified", "missing", "uncorroborated", "language-specific"])
        result = self.run_check("--write-doc")
        self.assertEqual(1, result.returncode)
        self.assertIn("missing の API が 1 件: org.example.Api1", result.stderr)
        self.assertIn("uncorroborated の API が 1 件: org.example.Api2", result.stderr)
        self.write_api_table(["verified", "language-specific"])
        self.assertEqual(0, self.run_check("--write-doc").returncode)
        self.assertEqual("", self.errors())

    def test_api_table_is_not_judged_unless_the_audit_is_a_contract(self):
        self.write_api_table(["missing"])
        self.data["entries"][-1]["category"] = "unresolved"
        self.assertEqual("", self.errors())
        self.data["entries"][-1]["category"] = "contract"
        self.assertIn("missing の API が 1 件", self.errors())
        (self.root / ledger.API_TABLE).unlink()
        self.assertIn("を読めない", self.errors())

    def check_issues(self, issues):
        path = self.root / "open-issues.json"
        path.write_text(json.dumps(issues), encoding="utf-8")
        return self.run_check("--open-issues-file", str(path))

    def test_open_parity_issue_outside_ledger_fails(self):
        # #1144: #1118 のように起票だけされて台帳に載らない差の issue を落とす。
        issues = [
            {"number": 767, "title": "parity: CST", "labels": []},
            {"number": 1118, "title": "Parity: farthestOffset が Rust だけ先", "labels": []},
            {"number": 1200, "title": "check CLI の差", "labels": [{"name": "parity"}]},
            {"number": 1201, "title": "parity: PR は数えない", "labels": [], "pull_request": {"url": "x"}},
            {"number": 1202, "title": "docs: 無関係", "labels": [{"name": "docs"}]},
        ]
        result = self.check_issues(issues)
        self.assertNotEqual(0, result.returncode)
        self.assertIn("2 件", result.stderr)
        self.assertIn("#1118", result.stderr)
        self.assertIn("#1200", result.stderr)
        for number in ("#767", "#1201", "#1202"):
            self.assertNotIn(number, result.stderr)
        # gh issue list --json の labels（名前の配列でなく object）も同じに読む。
        self.data["entries"][0]["issues"] += [1118, 1200]
        self.data["issues"].update({"1118": {"state": "OPEN", "title": "a"}, "1200": {"state": "OPEN", "title": "b"}})
        result = self.check_issues(issues)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("3 件すべて台帳から参照済み", result.stdout)

    def test_exclusions_need_reason_and_stale_ones_only_warn(self):
        issues = [{"number": 1144, "title": "parity の照合", "labels": []}]
        self.assertNotEqual(0, self.check_issues(issues).returncode)
        self.data[ledger.EXCLUSIONS] = [{"issue": 1144, "reason": "差の issue でない"}, {"issue": 9, "reason": "閉じた"}]
        result = self.check_issues(issues)
        self.assertEqual(0, result.returncode, result.stderr)
        self.assertIn("::warning::", result.stdout)
        self.assertIn("#9", result.stdout)
        self.assertEqual("", self.errors())
        self.data[ledger.EXCLUSIONS] = [{"issue": 1144, "reason": " "}, {"issue": 9, "reason": "a"},
                                        {"issue": 9, "reason": "b"}, {"issue": 767, "reason": "c"}]
        errors = self.errors()
        self.assertIn("理由が必要", errors)
        self.assertIn("重複: #9", errors)
        self.assertIn("#767 は台帳の項目から参照されている", errors)

    def test_missing_token_fails_without_network(self):
        env = {k: v for k, v in os.environ.items() if k not in ("GITHUB_TOKEN", "GH_TOKEN")}
        (self.root / ledger.LEDGER).write_text(json.dumps(self.data), encoding="utf-8")
        result = subprocess.run([sys.executable, str(SCRIPT), "--root", str(self.root), "--check-open-issues"],
                                capture_output=True, text=True, timeout=30, env=env)
        self.assertNotEqual(0, result.returncode)
        self.assertIn("GITHUB_TOKEN", result.stderr)

    def test_fetch_reads_all_pages_with_token(self):
        requests = []
        pages = [[{"number": n, "title": "t", "labels": []} for n in range(100)], [{"number": 100, "title": "t"}]]

        class Response(io.BytesIO):
            def __enter__(self):
                return self

            def __exit__(self, *args):
                self.close()

        def opener(request, timeout):
            requests.append(request)
            return Response(json.dumps(pages[len(requests) - 1]).encode("utf-8"))

        issues = ledger.fetch_open_issues("owner/repo", "secret", opener)
        self.assertEqual(101, len(issues))
        self.assertEqual(2, len(requests))
        self.assertIn("/repos/owner/repo/issues?state=open&per_page=100&page=2", requests[1].full_url)
        self.assertEqual("Bearer secret", requests[0].get_header("Authorization"))


if __name__ == "__main__":
    unittest.main()
