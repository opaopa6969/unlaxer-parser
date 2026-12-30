package org.unlaxer.dsl.bootstrap;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.Set;

import org.unlaxer.Parsed;
import org.unlaxer.StringSource;
import org.unlaxer.Token;
import org.unlaxer.context.ParseContext;
import org.unlaxer.dsl.bootstrap.UBNFAST.AnnotatedElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.Annotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.AtomicElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.BackrefAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.CatalogAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.DeclaresAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.BlockSettingValue;
import org.unlaxer.dsl.bootstrap.UBNFAST.ChoiceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.GlobalSetting;
import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.GroupElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.OwnedCaptureElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ReplayElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.CaptureScopeElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.EvalAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.InterleaveAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.KeyValuePair;
import org.unlaxer.dsl.bootstrap.UBNFAST.LeftAssocAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.MappingAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.LongestChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.UniqueLongestChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.NamePredicateAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.PredictiveChoiceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.BoundedRepeatElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ErrorElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.OneOrMoreElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.OptionalElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.DocAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.SkipAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.SeparatedElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.PrecedenceAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RepeatElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.RightAssocAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RootAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.ImportDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleRefElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.ScopeTreeAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.SequenceBody;
import org.unlaxer.dsl.bootstrap.UBNFAST.SettingValue;
import org.unlaxer.dsl.bootstrap.UBNFAST.SimpleAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.StringSettingValue;
import org.unlaxer.dsl.bootstrap.UBNFAST.TerminalElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.TokenDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.TypeofElement;
import org.unlaxer.dsl.bootstrap.UBNFAST.UBNFFile;
import org.unlaxer.dsl.bootstrap.UBNFAST.WhitespaceAnnotation;
import org.unlaxer.parser.Parser;
import org.unlaxer.parser.elementary.SingleQuotedParser;
import org.unlaxer.parser.elementary.WordParser;

/**
 * UBNF パースツリー（Token）を UBNFAST ノードに変換するマッパー。
 *
 * 使用方法:
 * <pre>
 *   UBNFAST.UBNFFile ast = UBNFMapper.parse(ubnfSource);
 * </pre>
 */
public class UBNFMapper {

    private final UBNFSourceSnapshot.Builder sourceSnapshot;
    /** Side tables of parameterized rules (#701); calls are placeholders until expansion. */
    private final List<ParameterizedRules.Call> calls = new ArrayList<>();
    private final java.util.IdentityHashMap<RuleDecl, List<ParameterizedRules.Param>> ruleParams = new java.util.IdentityHashMap<>();

    private UBNFMapper(UBNFSourceSnapshot.Builder sourceSnapshot) {
        this.sourceSnapshot = sourceSnapshot;
    }

    private <T> T bind(T node, Token token) {
        return sourceSnapshot == null ? node : sourceSnapshot.bind(node, token);
    }

    private <T> T synthetic(T node, Object from) {
        return sourceSnapshot == null ? node
            : sourceSnapshot.derive(node, from, UBNFSourceSnapshot.Kind.SYNTHETIC);
    }

    private <T> T extend(T node, Object from, Token last) {
        return sourceSnapshot == null ? node : sourceSnapshot.extend(node, from, last);
    }

    // =========================================================================
    // エントリーポイント
    // =========================================================================

    /**
     * UBNF ソース文字列をパースして AST に変換する。
     * 末尾に未消費の入力が残る場合（prefix 成功）も失敗として扱う。
     *
     * @param source UBNF ファイルの文字列
     * @return パース＋変換された UBNFFile AST ノード
     * @throws IllegalArgumentException パースに失敗した場合、または入力全体を消費できなかった場合
     */
    public static UBNFFile parse(String source) {
        // Parameterized rules need positions for their diagnostics; every other
        // grammar keeps the original position-free path.
        List<ParameterizedRules.Region> parameterized = ParameterizedRules.prescan(source);
        UBNFSourceSnapshot.Builder builder = ParameterizedRules.any(parameterized) ? new UBNFSourceSnapshot.Builder(source) : null;
        // @autoCommit rules are rewritten after expansion (#702), as in the native frontend.
        return AutoCommit.apply(new UBNFMapper(builder).parseInternal(source, parameterized), builder);
    }

    /**
     * Parse once and retain an owned, identity-indexed source snapshot alongside
     * the unchanged semantic AST. Imports are recorded, not resolved; parse each
     * imported source separately to retain its own origin.
     */
    public static UBNFSourceSnapshot parseWithSource(String source) {
        return parseWithSource(source, true);
    }

    /** The source as written: expanded, but without the {@code @autoCommit} rewrite (lint, #702). */
    public static UBNFSourceSnapshot parseWithSourceBeforeAutoCommit(String source) {
        return parseWithSource(source, false);
    }

    private static UBNFSourceSnapshot parseWithSource(String source, boolean autoCommit) {
        UBNFSourceSnapshot.Builder builder = new UBNFSourceSnapshot.Builder(source);
        UBNFFile ast = new UBNFMapper(builder).parseInternal(source, ParameterizedRules.prescan(source));
        if (autoCommit) ast = AutoCommit.apply(ast, builder);
        builder.origins.put(ast, new UBNFSourceSnapshot.Origin(
            new UBNFSourceSnapshot.Span(0, source.codePointCount(0, source.length())),
            UBNFSourceSnapshot.Kind.SOURCE));
        return new UBNFSourceSnapshot(ast, builder);
    }

    /** The grammar of a masked source, whose code points keep their positions (see {@link UBNFRecovery}). */
    static GrammarDecl recoverGrammar(String masked, UBNFSourceSnapshot.Builder builder, UBNFSourceSnapshot.Span span) {
        var file = new UBNFMapper(builder).parseInternal(masked, ParameterizedRules.prescan(masked));
        GrammarDecl grammar = file.grammars().get(0);
        builder.origins.put(grammar, new UBNFSourceSnapshot.Origin(span, UBNFSourceSnapshot.Kind.SOURCE));
        return grammar;
    }

    static UBNFSourceSnapshot snapshot(List<GrammarDecl> grammars, UBNFSourceSnapshot.Builder builder) {
        UBNFFile ast = AutoCommit.apply(new UBNFFile(List.copyOf(grammars)), builder);
        String source = builder.source;
        builder.origins.put(ast, new UBNFSourceSnapshot.Origin(
            new UBNFSourceSnapshot.Span(0, source.codePointCount(0, source.length())),
            UBNFSourceSnapshot.Kind.SOURCE));
        return new UBNFSourceSnapshot(ast, builder);
    }

    /** 構文失敗の位置と候補。既存の例外文言を保ち、CLI は diagnosticMessage() を使う。 */
    public static final class SyntaxException extends IllegalArgumentException {
        private final UBNFSourceSnapshot.Span span;
        private final List<String> expectedTokens;
        private final int line;
        private final int column;
        private final boolean baseParser;

        private SyntaxException(String message, String source, int offset, List<String> expectedTokens, boolean baseParser) {
            super(message);
            int total = source.codePointCount(0, source.length());
            int start = Math.max(0, Math.min(offset, total));
            this.span = new UBNFSourceSnapshot.Span(start, Math.min(start + 1, total));
            this.expectedTokens = List.copyOf(expectedTokens);
            this.baseParser = baseParser;
            int row = 1, col = 1, previous = -1;
            int limit = source.offsetByCodePoints(0, start);
            for (int at = 0; at < limit;) {
                int cp = source.codePointAt(at);
                at += Character.charCount(cp);
                if (cp == '\n' && previous == '\r') { /* CRLF は一つの改行 */ }
                else if (cp == '\r' || cp == '\n') { row++; col = 1; }
                else col++;
                previous = cp;
            }
            this.line = row;
            this.column = col;
        }
        public UBNFSourceSnapshot.Span span() { return span; }
        public List<String> expectedTokens() { return expectedTokens; }
        public int line() { return line; }
        public int column() { return column; }
        public String diagnosticMessage() {
            return "UBNF パース失敗: " + line + ":" + column + ": expected "
                + String.join(" or ", expectedTokens);
        }
    }

    /** authoring LSP と同じ base parser の最遠失敗を取得する。失敗時にだけ呼ぶ。 */
    public static SyntaxException syntaxFailure(String source, String message) {
        try (ParseContext context = new ParseContext(StringSource.createRootSource(source))) {
            Parsed parsed = UBNFParsers.getRootParser().parse(context);
            return syntaxFailure(source, message, context, parsed, true);
        }
    }

    /** base parser の情報を既に保持する例外は再利用し、同じ入力の再解析を避ける。 */
    public static SyntaxException syntaxFailure(String source, IllegalArgumentException error) {
        if (error instanceof SyntaxException syntax && syntax.baseParser) return syntax;
        return syntaxFailure(source, error.getMessage());
    }

    private static SyntaxException syntaxFailure(String source, String message, ParseContext context, Parsed parsed, boolean baseParser) {
        var failure = context.getParseFailureDiagnostics();
        int offset = parsed.isSucceeded() ? context.getConsumedPosition().value() : failure.getFarthestOffset();
        if (failure.hasFailureCandidate()) offset = Math.max(offset, failure.getFarthestOffset());
        var expected = failure.getExpectedTokens().stream()
            .filter(value -> value != null && !value.isBlank()).distinct().sorted().limit(20).toList();
        return new SyntaxException(message, source, offset, expected, baseParser);
    }

    private UBNFFile parseInternal(String source, List<ParameterizedRules.Region> parameterized) {
        StringSource stringSource = StringSource.createRootSource(source);
        try (ParseContext context = new ParseContext(stringSource)) {
            if (ParameterizedRules.any(parameterized)) {
                context.getGlobalScopeTreeMap().put(UBNFParsers.PARAMETERIZED_SYNTAX,
                    new UBNFParsers.ParameterizedSyntax(List.copyOf(parameterized), source.codePoints().toArray()));
            }
            Parser rootParser = UBNFParsers.getRootParser();
            Parsed parsed = rootParser.parse(context);
            if (false == parsed.isSucceeded()) {
                throw syntaxFailure(source, "UBNF パース失敗: " + source.substring(0, Math.min(80, source.length())), context, parsed, !ParameterizedRules.any(parameterized));
            }
            int consumed = consumedLength(parsed.getConsumed());
            if (consumed != source.length()) {
                throw syntaxFailure(source, "UBNF パース失敗: " + positionOf(source, consumed)
                    + " に未消費の入力があります: "
                    + source.substring(consumed, Math.min(consumed + 80, source.length())), context, parsed, !ParameterizedRules.any(parameterized));
            }
            UBNFFile file = toUBNFFile(parsed.getRootToken());
            return sourceSnapshot == null ? file : ParameterizedRules.expand(file, ruleParams, calls, sourceSnapshot);
        }
    }

    /** 消費済みトークンの文字列長。トークンが空、またはソースを持たない場合は 0。 */
    private static int consumedLength(org.unlaxer.Token token) {
        if (token == null || token.source == null) {
            return 0;
        }
        String text = token.source.sourceAsString();
        return text == null ? 0 : text.length();
    }

    /** 1 始まりの行・列（UTF-16 インデックス基準）。CRLF/LF どちらも改行として数える。 */
    private static String positionOf(String source, int offset) {
        int line = 1;
        int column = 1;
        int limit = Math.min(offset, source.length());
        for (int i = 0; i < limit; i++) {
            char c = source.charAt(i);
            if (c == '\n') {
                line++;
                column = 1;
            } else {
                column++;
            }
        }
        return "line " + line + ", column " + column;
    }

    // =========================================================================
    // import サポート
    // =========================================================================

    /**
     * import されたファイルのソース文字列を返す関数型インターフェース。
     * テスト時は Map ベースのインメモリ実装で差し替え可能。
     */
    @FunctionalInterface
    public interface ImportResolver {
        /**
         * @param path @import で指定されたパス文字列（シングルクォートを除いた値）
         * @return ファイル内容。解決できない場合は null を返す
         */
        String resolve(String path);

        /** Map ベースのインメモリ実装（テスト用） */
        static ImportResolver ofMap(Map<String, String> sources) {
            return path -> sources.get(path);
        }
    }

    /**
     * @import を解決しながら UBNF をパースする。
     * 循環 import は {@link IllegalStateException} をスローする。
     *
     * @param source       メインの UBNF ソース文字列
     * @param resolver     import パスをソース文字列に変換するリゾルバー
     * @return パース＋import 解決済みの UBNFFile
     */
    public static UBNFFile parseWithImports(String source, ImportResolver resolver) {
        Map<String, GrammarDecl> resolved = new HashMap<>();
        Set<String> inStack = new HashSet<>();
        UBNFFile file = parse(source);
        for (GrammarDecl grammar : file.grammars()) {
            resolveImports(grammar, resolver, resolved, inStack);
        }
        return new UBNFFile(file.grammars().stream()
            .map(g -> attachImportedGrammars(g, resolved))
            .toList());
    }

    private static void resolveImports(
            GrammarDecl grammar,
            ImportResolver resolver,
            Map<String, GrammarDecl> resolved,
            Set<String> inStack) {
        for (ImportDecl imp : grammar.imports()) {
            String path = imp.path();
            if (resolved.containsKey(path)) {
                continue;
            }
            if (inStack.contains(path)) {
                throw new IllegalStateException(
                    "循環 import を検出しました: " + path + " (スタック: " + inStack + ")");
            }
            String importedSource = resolver.resolve(path);
            if (importedSource == null) {
                throw new IllegalArgumentException("import が解決できません: '" + path + "'");
            }
            inStack.add(path);
            UBNFFile importedFile = parse(importedSource);
            for (GrammarDecl importedGrammar : importedFile.grammars()) {
                resolveImports(importedGrammar, resolver, resolved, inStack);
                resolved.put(path, importedGrammar);
            }
            inStack.remove(path);
        }
    }

    private static GrammarDecl attachImportedGrammars(
            GrammarDecl grammar, Map<String, GrammarDecl> resolved) {
        if (grammar.imports().isEmpty()) {
            return grammar;
        }
        // import されたルール/トークンを名前空間付きで統合
        List<TokenDecl> allTokens = new ArrayList<>(grammar.tokens());
        List<RuleDecl> allRules = new ArrayList<>(grammar.rules());
        for (ImportDecl imp : grammar.imports()) {
            GrammarDecl imported = resolved.get(imp.path());
            if (imported == null) {
                continue;
            }
            String alias = imp.alias();
            // トークンを alias.TokenName として追加
            for (TokenDecl token : imported.tokens()) {
                allTokens.add(prefixTokenDecl(token, alias));
            }
            // ルールを alias.RuleName として追加
            for (RuleDecl rule : imported.rules()) {
                allRules.add(prefixRuleDecl(rule, alias));
            }
        }
        return new GrammarDecl(grammar.name(), grammar.imports(),
            grammar.settings(), allTokens, allRules);
    }

    private static TokenDecl prefixTokenDecl(TokenDecl token, String alias) {
        String prefixed = alias + "." + token.name();
        if (token instanceof TokenDecl.Declarative t) {
            return new TokenDecl.Declarative(prefixed, LexicalCompiler.prefix(t.expression(), alias));
        }
        if (token instanceof UBNFAST.TokenDecl.Simple t) {
            return new UBNFAST.TokenDecl.Simple(prefixed, t.parserClass());
        }
        if (token instanceof UBNFAST.TokenDecl.Adapter t) {
            return new UBNFAST.TokenDecl.Adapter(prefixed, t.id(), t.version());
        }
        if (token instanceof UBNFAST.TokenDecl.Until t) {
            return new UBNFAST.TokenDecl.Until(prefixed, t.terminator());
        }
        if (token instanceof UBNFAST.TokenDecl.Negation t) {
            return new UBNFAST.TokenDecl.Negation(prefixed, t.excludedChars());
        }
        if (token instanceof UBNFAST.TokenDecl.Lookahead t) {
            return new UBNFAST.TokenDecl.Lookahead(prefixed, t.pattern());
        }
        if (token instanceof UBNFAST.TokenDecl.NegativeLookahead t) {
            return new UBNFAST.TokenDecl.NegativeLookahead(prefixed, t.pattern());
        }
        if (token instanceof UBNFAST.TokenDecl.Any t) {
            return new UBNFAST.TokenDecl.Any(prefixed);
        }
        if (token instanceof UBNFAST.TokenDecl.Eof t) {
            return new UBNFAST.TokenDecl.Eof(prefixed);
        }
        if (token instanceof UBNFAST.TokenDecl.Empty t) {
            return new UBNFAST.TokenDecl.Empty(prefixed);
        }
        if (token instanceof UBNFAST.TokenDecl.CharRange t) {
            return new UBNFAST.TokenDecl.CharRange(prefixed, t.min(), t.max());
        }
        if (token instanceof UBNFAST.TokenDecl.CaseInsensitive t) {
            return new UBNFAST.TokenDecl.CaseInsensitive(prefixed, t.word());
        }
        if (token instanceof UBNFAST.TokenDecl.Regex t) {
            return new UBNFAST.TokenDecl.Regex(prefixed, t.pattern());
        }
        throw new IllegalStateException("unhandled " + token);
    }

    private static RuleDecl prefixRuleDecl(RuleDecl rule, String alias) {
        String prefixed = alias + "." + rule.name();
        return new RuleDecl(rule.annotations(), prefixed, rule.body());
    }

    // =========================================================================
    // ファイルレベル変換
    // =========================================================================

    UBNFFile toUBNFFile(Token token) {
        return bind(mapUBNFFile(token), token);
    }

    private UBNFFile mapUBNFFile(Token token) {
        List<GrammarDecl> grammars = findDescendants(token, UBNFParsers.GrammarDeclParser.class)
            .stream()
            .map(this::toGrammarDecl)
            .toList();
        return new UBNFFile(grammars);
    }

    GrammarDecl toGrammarDecl(Token token) {
        return bind(mapGrammarDecl(token), token);
    }

    private GrammarDecl mapGrammarDecl(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String name = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();

        List<ImportDecl> imports = findDescendants(token, UBNFParsers.ImportDeclParser.class)
            .stream()
            .map(this::toImportDecl)
            .toList();

        List<GlobalSetting> settings = findDescendants(token, UBNFParsers.GlobalSettingParser.class)
            .stream()
            .map(this::toGlobalSetting)
            .toList();

        List<TokenDecl> tokens = findDescendants(token, UBNFParsers.TokenDeclParser.class)
            .stream()
            .map(value -> toTokenDecl(value, settings.stream().anyMatch(setting -> setting.key().equals("ubnf")
                && setting.value() instanceof StringSettingValue version && version.value().equals("v2"))))
            .toList();

        List<RuleDecl> rules = findDescendants(token, UBNFParsers.RuleDeclParser.class)
            .stream()
            .map(this::toRuleDecl)
            .toList();

        var grammar = LexicalCompiler.resolveScalarBuiltins(new GrammarDecl(name, imports, settings, tokens, rules));
        var tokenSources = findDescendants(token, UBNFParsers.TokenDeclParser.class);
        for (int i = 0; i < grammar.tokens().size(); i++) bind(grammar.tokens().get(i), tokenSources.get(i));
        return grammar;
    }

    ImportDecl toImportDecl(Token token) {
        return bind(mapImportDecl(token), token);
    }

    private ImportDecl mapImportDecl(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String alias = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        List<Token> strings = findDescendants(token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        String path = strings.isEmpty() ? "" : stripQuotes(strings.get(0).source.toString().trim());
        return new ImportDecl(alias, path);
    }

    // =========================================================================
    // グローバル設定変換
    // =========================================================================

    GlobalSetting toGlobalSetting(Token token) {
        return bind(mapGlobalSetting(token), token);
    }

    private GlobalSetting mapGlobalSetting(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String key = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        SettingValue value = toSettingValue(token);
        if (key.equals("ubnf") && value instanceof StringSettingValue version && version.value().equals("2")) {
            value = synthetic(new StringSettingValue("v2"), value);
        }
        return new GlobalSetting(key, value);
    }

    SettingValue toSettingValue(Token token) {
        return bind(mapSettingValue(token), token);
    }

    private SettingValue mapSettingValue(Token token) {
        List<Token> blockTokens = findDescendants(token, UBNFParsers.BlockSettingValueParser.class);
        if (false == blockTokens.isEmpty()) {
            return toBlockSettingValue(blockTokens.get(0));
        }
        List<Token> stringTokens = findDescendants(token, UBNFParsers.StringSettingValueParser.class);
        if (false == stringTokens.isEmpty()) {
            return toStringSettingValue(stringTokens.get(0));
        }
        return new StringSettingValue("");
    }

    StringSettingValue toStringSettingValue(Token token) {
        return bind(mapStringSettingValue(token), token);
    }

    private StringSettingValue mapStringSettingValue(Token token) {
        List<Token> dottedTokens = findDescendants(token, UBNFParsers.DottedIdentifierParser.class);
        // A composite token's source includes delimiter comments; only identifier
        // leaves belong to the setting value (including comments between dots).
        String value = dottedTokens.isEmpty() ? findDescendants(token, WordParser.class).get(0).source.toString() : findDescendants(dottedTokens.get(0), UBNFParsers.IdentifierParser.class)
            .stream().map(identifier -> identifier.source.toString().trim())
            .collect(java.util.stream.Collectors.joining("."));
        return new StringSettingValue(value);
    }

    BlockSettingValue toBlockSettingValue(Token token) {
        return bind(mapBlockSettingValue(token), token);
    }

    private BlockSettingValue mapBlockSettingValue(Token token) {
        List<KeyValuePair> entries = findDescendants(token, UBNFParsers.KeyValuePairParser.class)
            .stream()
            .map(this::toKeyValuePair)
            .toList();
        return new BlockSettingValue(entries);
    }

    KeyValuePair toKeyValuePair(Token token) {
        return bind(mapKeyValuePair(token), token);
    }

    private KeyValuePair mapKeyValuePair(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        List<Token> strings = findDescendants(token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        String key = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        String value = strings.isEmpty() ? "" : stripQuotes(strings.get(0).source.toString().trim());
        return new KeyValuePair(key, value);
    }

    // =========================================================================
    // トークン宣言変換
    // =========================================================================

    TokenDecl toTokenDecl(Token token) {
        return toTokenDecl(token, false);
    }

    private TokenDecl toTokenDecl(Token token, boolean formatTwo) {
        return bind(mapTokenDecl(token, formatTwo), token);
    }

    private TokenDecl mapTokenDecl(Token token, boolean formatTwo) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String name = identifiers.size() > 0 ? identifiers.get(0).source.toString().trim() : "";

        var lexical = findDescendants(token, LexicalBodyParser.class);
        if (!lexical.isEmpty()) {
            Token body = lexical.get(0);
            String source = body.source.toString();
            try { return new TokenDecl.Declarative(name, LexicalSyntax.parse(source).expression()); }
            catch (LexicalSyntax.ClassLiteralException error) {
                int base = body.source.offsetFromRoot().value();
                throw classLiteralError(error, body.source.root().toString(),
                    base + source.codePointCount(0, error.start), base + source.codePointCount(0, error.end));
            }
        }

        List<Token> adapterTokens = findDescendants(token, UBNFParsers.AdapterExpressionParser.class);
        if (!adapterTokens.isEmpty()) {
            Token adapter = adapterTokens.get(0);
            String id = extractQuotedValue(adapter);
            List<Token> versions = findDescendants(adapter, UBNFParsers.UnsignedIntegerParser.class);
            String version = versions.isEmpty() ? "" : digits(versions.get(0));
            return new TokenDecl.Adapter(name, id, version);
        }

        // UNTIL('terminator') 形式のチェック
        List<Token> untilTokens = findDescendants(token, UBNFParsers.UntilExpressionParser.class);
        if (!untilTokens.isEmpty()) {
            String terminator = extractQuotedValue(untilTokens.get(0));
            return new TokenDecl.Until(name, terminator);
        }

        // NEGATION('chars') 形式のチェック
        List<Token> negTokens = findDescendants(token, UBNFParsers.NegationExpressionParser.class);
        if (!negTokens.isEmpty()) {
            String excludedChars = formatTwo
                ? decodeClassLiteral(findDescendants(negTokens.get(0), org.unlaxer.parser.elementary.SingleQuotedParser.class).get(0))
                : extractQuotedValue(negTokens.get(0));
            return new TokenDecl.Negation(name, excludedChars);
        }

        // LOOKAHEAD('pattern') 形式のチェック
        List<Token> laTokens = findDescendants(token, UBNFParsers.LookaheadExpressionParser.class);
        if (!laTokens.isEmpty()) {
            String pattern = extractQuotedValue(laTokens.get(0));
            return new TokenDecl.Lookahead(name, pattern);
        }

        // NEGATIVE_LOOKAHEAD('pattern') 形式のチェック
        List<Token> nlaTokens = findDescendants(token, UBNFParsers.NegativeLookaheadExpressionParser.class);
        if (!nlaTokens.isEmpty()) {
            String pattern = extractQuotedValue(nlaTokens.get(0));
            return new TokenDecl.NegativeLookahead(name, pattern);
        }

        // CHAR_RANGE('a','z') 形式のチェック
        List<Token> charRangeTokens = findDescendants(token, UBNFParsers.CharRangeExpressionParser.class);
        if (!charRangeTokens.isEmpty()) {
            List<Token> quoted = findDescendants(
                charRangeTokens.get(0),
                org.unlaxer.parser.elementary.SingleQuotedParser.class
            );
            if (quoted.size() != 2) {
                throw new IllegalArgumentException("CHAR_RANGE token " + name + " requires two boundaries");
            }
            if (formatTwo) {
                int min = classBoundary(quoted.get(0));
                int max = classBoundary(quoted.get(1));
                try { CodePointEscapes.validateRange(min, max); }
                catch (IllegalArgumentException error) { throw classLiteralError(error, quoted.get(0)); }
                if (min > 0xffff || max > 0xffff) {
                    return new TokenDecl.Declarative(name, new org.unlaxer.dsl.runtime.LexicalExpression(
                        org.unlaxer.dsl.runtime.LexicalExpression.Op.RANGE, "", min, max, List.of()));
                }
                return new TokenDecl.CharRange(name, (char) min, (char) max);
            }
            char min = charRangeBoundary(name, "minimum", stripQuotes(quoted.get(0).source.toString().trim()));
            char max = charRangeBoundary(name, "maximum", stripQuotes(quoted.get(1).source.toString().trim()));
            return new TokenDecl.CharRange(name, min, max);
        }

        // CI('word') 形式のチェック
        List<Token> ciTokens = findDescendants(token, UBNFParsers.CIExpressionParser.class);
        if (!ciTokens.isEmpty()) {
            String word = extractQuotedValue(ciTokens.get(0));
            return new TokenDecl.CaseInsensitive(name, word);
        }

        // REGEX('pattern') 形式のチェック
        List<Token> regexTokens = findDescendants(token, UBNFParsers.RegexExpressionParser.class);
        if (!regexTokens.isEmpty()) {
            throw RegexRetirement.at(regexTokens.get(0), 5);
        }

        // ANY / EOF / EMPTY (parameterless) のチェック
        List<Token> anyTokens = findDescendants(token, UBNFParsers.AnyKeywordParser.class);
        if (!anyTokens.isEmpty()) return new TokenDecl.Any(name);

        List<Token> eofTokens = findDescendants(token, UBNFParsers.EofKeywordParser.class);
        if (!eofTokens.isEmpty()) return new TokenDecl.Eof(name);

        List<Token> emptyTokens = findDescendants(token, UBNFParsers.EmptyKeywordParser.class);
        if (!emptyTokens.isEmpty()) return new TokenDecl.Empty(name);

        // QualifiedClassNameParser ノードからドット区切りクラス名を再構築する。
        // IDENTIFIER { '.' IDENTIFIER } の各 Identifier を "." で結合する。
        List<Token> qualifiedTokens = findDescendants(token, UBNFParsers.QualifiedClassNameParser.class);
        String parserClass;
        if (!qualifiedTokens.isEmpty()) {
            List<Token> segments = findDescendants(qualifiedTokens.get(0), UBNFParsers.IdentifierParser.class);
            parserClass = segments.stream()
                .map(t -> firstWord(t.source.toString()))
                .filter(s -> !s.isEmpty())
                .collect(java.util.stream.Collectors.joining("."));
        } else {
            // フォールバック: 旧形式（単純 IDENTIFIER）
            parserClass = identifiers.size() > 1
                ? firstWord(identifiers.get(1).source.toString())
                : "";
        }
        if (RegexRetirement.legacyClass(parserClass)) {
            Token origin = qualifiedTokens.isEmpty() ? identifiers.get(1) : qualifiedTokens.get(0);
            throw RegexRetirement.at(origin, parserClass.codePointCount(0, parserClass.length()));
        }
        if (parserClass.equals("XID_IDENTIFIER")) {
            return new TokenDecl.Declarative(name, org.unlaxer.dsl.runtime.LexicalExpression.leaf(
                org.unlaxer.dsl.runtime.LexicalExpression.Op.XID_IDENTIFIER, ""));
        }
        return new TokenDecl.Simple(name, parserClass);
    }

    /** 文字列から先頭の空白を除き、最初の空白文字より前の部分だけを返す。 */
    private String firstWord(String text) {
        String trimmed = text.trim();
        for (int i = 0; i < trimmed.length(); i++) {
            if (Character.isWhitespace(trimmed.charAt(i))) {
                return trimmed.substring(0, i);
            }
        }
        return trimmed;
    }

    // =========================================================================
    // ルール宣言変換
    // =========================================================================

    RuleDecl toRuleDecl(Token token) {
        return bind(mapRuleDecl(token), token);
    }

    private RuleDecl mapRuleDecl(Token token) {
        List<Annotation> annotations = collectAnnotations(token);

        // アノテーション内の identifier を誤検出しないよう直接子だけを見る
        String name = token.filteredChildren.stream()
            .filter(t -> t.parser.getClass() == UBNFParsers.IdentifierParser.class)
            .map(t -> t.source.toString().trim())
            .findFirst()
            .orElse("");

        List<Token> bodyTokens = findDescendants(token, UBNFParsers.ChoiceBodyParser.class);
        RuleBody body = bodyTokens.isEmpty()
            ? new SequenceBody(List.of())
            : toChoiceBody(bodyTokens.get(0));

        RuleDecl rule = new RuleDecl(annotations, name, body);
        List<Token> parameterLists = findDescendants(token, UBNFParsers.RuleParameterListParser.class);
        if (!parameterLists.isEmpty()) {
            List<ParameterizedRules.Param> list = new ArrayList<>();
            for (Token parameter : findDescendants(parameterLists.get(0), UBNFParsers.RuleParameterParser.class)) {
                String parameterName = findDescendants(parameter, UBNFParsers.IdentifierParser.class).get(0).source.toString().trim();
                boolean byValue = !findDescendants(parameter, UBNFParsers.ValueParameterMarkerParser.class).isEmpty();
                // f/k (#1114): k as written, saturated like the native frontend; the range is checked later.
                Integer arity = null;
                List<Token> arities = findDescendants(parameter, UBNFParsers.UnsignedIntegerParser.class);
                if (!arities.isEmpty()) {
                    String digits = arities.get(0).source.toString().trim();
                    long value = 0;
                    // The token may carry the trivia that follows it; read the digit run only.
                    for (int i = 0; i < digits.length() && digits.charAt(i) >= '0' && digits.charAt(i) <= '9'
                            && value <= Integer.MAX_VALUE; i++) value = value * 10 + (digits.charAt(i) - '0');
                    arity = (int) Math.min(value, Integer.MAX_VALUE);
                }
                list.add(new ParameterizedRules.Param(parameterName, byValue, arity));
            }
            ruleParams.put(rule, List.copyOf(list));
        }
        return rule;
    }

    // =========================================================================
    // アノテーション変換
    // =========================================================================

    List<Annotation> collectAnnotations(Token token) {
        List<Annotation> result = new ArrayList<>();
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == UBNFParsers.RootAnnotationParser.class) {
                result.add(bind(new RootAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.MappingAnnotationParser.class) {
                result.add(toMappingAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.EvalAnnotationParser.class) {
                result.add(toEvalAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.WhitespaceAnnotationParser.class) {
                result.add(toWhitespaceAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.LexicalContextAnnotationParser.class) {
                List<Token> lists = findDescendants(child, UBNFParsers.LexicalContextListParser.class);
                List<String> tokens = findDescendants(lists.get(0), org.unlaxer.parser.elementary.SingleQuotedParser.class).stream()
                    .map(value -> stripQuotes(value.source.toString().trim())).toList();
                List<String> literals = lists.size() < 2 ? List.of() : findDescendants(lists.get(1), org.unlaxer.parser.elementary.SingleQuotedParser.class).stream()
                    .map(value -> stripQuotes(value.source.toString().trim())).toList();
                result.add(bind(new UBNFAST.LexicalContextAnnotation(tokens, literals), child));
            } else if (child.parser.getClass() == UBNFParsers.InterleaveAnnotationParser.class) {
                result.add(toInterleaveAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.BackrefAnnotationParser.class) {
                result.add(toBackrefAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.ScopeTreeAnnotationParser.class) {
                result.add(toScopeTreeAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.DeclaresWithDescriptionAnnotationParser.class) {
                result.add(toDeclaresWithDescriptionAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.DeclaresAnnotationParser.class) {
                result.add(toDeclaresAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.CatalogAnnotationParser.class) {
                result.add(toCatalogAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.LeftAssocAnnotationParser.class) {
                result.add(bind(new LeftAssocAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.RightAssocAnnotationParser.class) {
                result.add(bind(new RightAssocAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.LongestChoiceAnnotationParser.class) {
                result.add(bind(new LongestChoiceAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.UniqueLongestChoiceAnnotationParser.class) {
                result.add(bind(new UniqueLongestChoiceAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.PredicateAnnotationParser.class) {
                var values = findDescendants(child, org.unlaxer.parser.elementary.SingleQuotedParser.class);
                if (values.size() != 1) throw new IllegalArgumentException("invalid @predicate arguments");
                result.add(bind(new UBNFAST.PredicateAnnotation(stripQuotes(values.get(0).source.toString().trim())), child));
            } else if (child.parser.getClass() == UBNFParsers.NamePredicateAnnotationParser.class) {
                var values = findDescendants(child, org.unlaxer.parser.elementary.SingleQuotedParser.class)
                    .stream().map(value -> stripQuotes(value.source.toString().trim())).toList();
                if (values.size() != 4) throw new IllegalArgumentException("invalid @namePredicate arguments");
                result.add(bind(new NamePredicateAnnotation(values.get(0), values.get(1), values.get(2), values.get(3)), child));
            } else if (child.parser.getClass() == UBNFParsers.PredictiveChoiceAnnotationParser.class) {
                result.add(bind(new PredictiveChoiceAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.PrecedenceAnnotationParser.class) {
                result.add(toPrecedenceAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.DocAnnotationParser.class) {
                result.add(toDocAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.RecoveryAnnotationParser.class) {
                result.add(toRecoveryAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.SkipAnnotationParser.class) {
                result.add(bind(new SkipAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.EnumAnnotationParser.class) {
                result.add(bind(new UBNFAST.EnumAnnotation(), child));
            } else if (child.parser.getClass() == UBNFParsers.CommonFieldAnnotationParser.class) {
                result.add(toCommonFieldAnnotation(child));
            } else if (child.parser.getClass() == UBNFParsers.SimpleAnnotationParser.class) {
                result.add(toSimpleAnnotation(child));
            } else if (child.parser.getClass() != UBNFParsers.RuleBodyParser.class
                    && child.parser.getClass() != UBNFParsers.ChoiceBodyParser.class
                    && child.parser.getClass() != UBNFParsers.RuleParameterListParser.class) {
                // ZeroOrMore コンテナなど → 中を再帰検索。注釈は規則名の前にしかないので、
                // 入れ子の深い規則本体には降りない（再帰の深さを注釈の並びに限る）。
                result.addAll(collectAnnotations(child));
            }
        }
        return result;
    }

    MappingAnnotation toMappingAnnotation(Token token) {
        return bind(mapMappingAnnotation(token), token);
    }

    private MappingAnnotation mapMappingAnnotation(Token token) {
        // Class name is the first DottedIdentifier under @mapping(...).
        // It may be a single name ("Foo") or dotted ("Outer.Inner") — both are
        // preserved verbatim, and ASTGenerator decides how to render them
        // (flat record vs sealed-interface-with-inner-record).
        List<Token> dottedIds = findDescendants(token, UBNFParsers.DottedIdentifierParser.class);
        String className = dottedIds.isEmpty()
            ? ""
            : findDescendants(dottedIds.get(0), UBNFParsers.IdentifierParser.class).stream()
                .map(identifier -> identifier.source.toString().trim())
                .collect(java.util.stream.Collectors.joining("."));

        List<String> paramNames = new ArrayList<>();
        List<Token> paramTokens = findDescendants(token, UBNFParsers.ParameterListParser.class);
        if (false == paramTokens.isEmpty()) {
            findDescendants(paramTokens.get(0), UBNFParsers.IdentifierParser.class)
                .stream()
                .map(t -> t.source.toString().trim())
                .forEach(paramNames::add);
        }
        return new MappingAnnotation(className, List.copyOf(paramNames));
    }

    EvalAnnotation toEvalAnnotation(Token token) {
        return bind(mapEvalAnnotation(token), token);
    }

    private EvalAnnotation mapEvalAnnotation(Token token) {
        List<Token> quoted = findDescendants(token, SingleQuotedParser.class);
        String kind = stripQuotes(quoted.get(0).source.toString().trim());
        String strategy = null;
        Map<String, String> params = new LinkedHashMap<>();
        for (Token paramToken : findDescendants(token, UBNFParsers.EvalParamParser.class)) {
            String key = findDescendants(paramToken, UBNFParsers.IdentifierParser.class)
                .get(0).source.toString().trim();
            String value = stripQuotes(findDescendants(paramToken, SingleQuotedParser.class)
                .get(0).source.toString().trim());
            if (key.equals("kind") || params.containsKey(key) || (key.equals("strategy") && strategy != null)) {
                throw new IllegalArgumentException("duplicate @eval argument " + key);
            }
            if (key.equals("strategy")) strategy = value;
            else params.put(key, value);
        }
        // Source order, as the native frontend keeps it; Map.copyOf iterates in a per-JVM order.
        return new EvalAnnotation(kind, strategy == null ? "default" : strategy,
            java.util.Collections.unmodifiableMap(params));
    }

    WhitespaceAnnotation toWhitespaceAnnotation(Token token) {
        return bind(mapWhitespaceAnnotation(token), token);
    }

    private WhitespaceAnnotation mapWhitespaceAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.DottedIdentifierParser.class);
        Optional<String> style = identifiers.isEmpty()
            ? Optional.empty()
            // Spaces and comments around the dot are not part of the token name.
            : Optional.of(findDescendants(identifiers.get(0), UBNFParsers.IdentifierParser.class).stream()
                .map(name -> name.source.toString().trim()).collect(java.util.stream.Collectors.joining(".")));
        return new WhitespaceAnnotation(style);
    }

    InterleaveAnnotation toInterleaveAnnotation(Token token) {
        return bind(mapInterleaveAnnotation(token), token);
    }

    private InterleaveAnnotation mapInterleaveAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String profile = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new InterleaveAnnotation(profile);
    }

    BackrefAnnotation toBackrefAnnotation(Token token) {
        return bind(mapBackrefAnnotation(token), token);
    }

    private BackrefAnnotation mapBackrefAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String name = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new BackrefAnnotation(name);
    }

    ScopeTreeAnnotation toScopeTreeAnnotation(Token token) {
        return bind(mapScopeTreeAnnotation(token), token);
    }

    private ScopeTreeAnnotation mapScopeTreeAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String mode = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new ScopeTreeAnnotation(mode);
    }

    DeclaresAnnotation toDeclaresAnnotation(Token token) {
        return bind(mapDeclaresAnnotation(token), token);
    }

    private DeclaresAnnotation mapDeclaresAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String symbolCapture = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new DeclaresAnnotation(symbolCapture, null);
    }

    DeclaresAnnotation toDeclaresWithDescriptionAnnotation(Token token) {
        return bind(mapDeclaresWithDescriptionAnnotation(token), token);
    }

    private DeclaresAnnotation mapDeclaresWithDescriptionAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String symbolCapture = identifiers.size() > 0 ? identifiers.get(0).source.toString().trim() : "";
        String description = identifiers.size() > 1 ? identifiers.get(1).source.toString().trim() : null;
        return new DeclaresAnnotation(symbolCapture, description);
    }

    CatalogAnnotation toCatalogAnnotation(Token token) {
        return bind(mapCatalogAnnotation(token), token);
    }

    private CatalogAnnotation mapCatalogAnnotation(Token token) {
        List<Token> quoted = findDescendants(token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        String context = quoted.isEmpty() ? "" : stripQuotes(quoted.get(0).source.toString().trim());
        return new CatalogAnnotation(context);
    }

    RecoveryAnnotation toRecoveryAnnotation(Token token) {
        return bind(mapRecoveryAnnotation(token), token);
    }

    private RecoveryAnnotation mapRecoveryAnnotation(Token token) {
        // Detect sync mode by presence of SingleQuotedParser descendant
        List<Token> quoted = findDescendants(token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        if (false == quoted.isEmpty()) {
            String syncValue = stripQuotes(quoted.get(0).source.toString().trim());
            List<String> syncTokens = java.util.Arrays.stream(syncValue.split(","))
                .map(UBNFMapper::syncToken)
                .filter(s -> false == s.isEmpty())
                .toList();
            return new RecoveryAnnotation(UBNFAST.RecoveryMode.SYNC, syncTokens);
        }
        // Detect auto vs skip by looking for WordParser descendants
        List<Token> wordTokens = findDescendants(token, org.unlaxer.parser.elementary.WordParser.class);
        boolean hasAutoKeyword = wordTokens.stream()
            .anyMatch(t -> "auto".equals(t.source.toString().trim()));
        if (hasAutoKeyword) {
            return new RecoveryAnnotation(UBNFAST.RecoveryMode.AUTO, List.of());
        }
        return new RecoveryAnnotation(UBNFAST.RecoveryMode.SKIP, List.of());
    }

    /**
     * One entry of a {@code sync='...'} list. An entry is trimmed like {@link String#trim()}, except
     * that a blank entry keeps its line breaks: {@code '\n'} is a sync token, not an empty entry (#1212).
     */
    private static String syncToken(String entry) {
        String trimmed = entry.trim();
        if (false == trimmed.isEmpty()) {
            return trimmed;
        }
        int start = 0;
        int end = entry.length();
        while (start < end && false == isLineBreak(entry.charAt(start))) {
            start++;
        }
        while (start < end && false == isLineBreak(entry.charAt(end - 1))) {
            end--;
        }
        return entry.substring(start, end);
    }

    private static boolean isLineBreak(char c) {
        return c == '\n' || c == '\r';
    }

    UBNFAST.CommonFieldAnnotation toCommonFieldAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        List<String> fieldNames = identifiers.stream()
            .map(t -> t.source.toString().trim())
            .toList();
        return bind(new UBNFAST.CommonFieldAnnotation(fieldNames), token);
    }

    SimpleAnnotation toSimpleAnnotation(Token token) {
        return bind(mapSimpleAnnotation(token), token);
    }

    private SimpleAnnotation mapSimpleAnnotation(Token token) {
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        String name = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new SimpleAnnotation(name);
    }

    DocAnnotation toDocAnnotation(Token token) {
        return bind(mapDocAnnotation(token), token);
    }

    private DocAnnotation mapDocAnnotation(Token token) {
        List<Token> quoted = findDescendants(
            token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        String text = quoted.isEmpty() ? "" : stripQuotes(quoted.get(0).source.toString().trim());
        return new DocAnnotation(text);
    }

    PrecedenceAnnotation toPrecedenceAnnotation(Token token) {
        var annotation = bind(mapPrecedenceAnnotation(token), token);
        if (PrecedenceLevels.overflow(annotation)) {
            var positions = sourceSnapshot != null ? sourceSnapshot
                : new UBNFSourceSnapshot.Builder(token.source.root().toString());
            PrecedenceLevels.remember(annotation, positions.tokenSpan(token).orElseThrow());
        }
        return annotation;
    }

    private PrecedenceAnnotation mapPrecedenceAnnotation(Token token) {
        List<Token> numberTokens = findDescendants(token, UBNFParsers.UnsignedIntegerParser.class);
        int level = numberTokens.isEmpty()
            ? 0
            : BoundedQuantifiers.bound(digits(numberTokens.get(0)));
        return new PrecedenceAnnotation(level);
    }

    // =========================================================================
    // ルール本体変換
    // =========================================================================

    /** The digits of an UnsignedInteger, whose own source includes the trivia around them. */
    private static String digits(Token token) {
        return findDescendants(token, org.unlaxer.parser.combinator.OneOrMore.class).get(0).source.toString();
    }

    ChoiceBody toChoiceBody(Token token) {
        return bind(mapChoiceBody(token), token);
    }

    private ChoiceBody mapChoiceBody(Token token) {
        List<Token> sequenceTokens = findDescendants(token, UBNFParsers.SequenceBodyParser.class);
        List<SequenceBody> alternatives = sequenceTokens.stream()
            .map(this::toSequenceBody)
            .toList();
        return new ChoiceBody(alternatives.isEmpty() ? List.of() : alternatives);
    }

    SequenceBody toSequenceBody(Token token) {
        return bind(mapSequenceBody(token), token);
    }

    private SequenceBody mapSequenceBody(Token token) {
        List<Token> elementTokens = findDescendants(token, UBNFParsers.AnnotatedElementParser.class);
        List<AnnotatedElement> elements = elementTokens.stream()
            .map(this::toAnnotatedElement)
            .toList();
        // Fix the "typeof" capture name issue:
        // If we have an element with captureName="typeof" followed by a GroupElement,
        // this was incorrectly parsed. We need to reconstruct it as a @typeof constraint
        // on the following element.
        elements = fixTypeofCaptureName(elements);
        return new SequenceBody(elements);
    }

    /**
     * Fix the "typeof" capture name issue that occurs when @typeof(...) is parsed as:
     * - Element 1: something with captureName="typeof"
     * - Element 2: GroupElement(containing the identifier)
     * - Element 3: the actual element with @capture
     *
     * We reconstruct this as:
     * - Element: @typeof(identifier) element @capture
     */
    List<AnnotatedElement> fixTypeofCaptureName(List<AnnotatedElement> elements) {
        List<AnnotatedElement> result = new ArrayList<>();
        int i = 0;
        while (i < elements.size()) {
            AnnotatedElement current = elements.get(i);
            // Check if current has captureName="typeof" and is followed by GroupElement and RuleRefElement
            if (i + 2 < elements.size() &&
                current.captureName().isPresent() &&
                "typeof".equals(current.captureName().get()) &&
                elements.get(i + 1).element() instanceof GroupElement group &&
                elements.get(i + 2).element() instanceof RuleRefElement ref &&
                elements.get(i + 2).captureName().isPresent()) {

                // Extract the identifier from the GroupElement (should be in the body)
                // The groupElement contains the identifier in parentheses
                String identifier = extractIdentifierFromGroup(group);

                // Remove the "typeof" capture name from current element
                AnnotatedElement fixedCurrent = new AnnotatedElement(
                    current.element(),
                    Optional.empty(),  // Remove the "typeof" capture name
                    current.typeofConstraint()
                );
                result.add(fixedCurrent);

                // Create a new element with @typeof constraint on the RuleRefElement
                AnnotatedElement nextElement = elements.get(i + 2);
                AnnotatedElement fixedNext = new AnnotatedElement(
                    nextElement.element(),
                    nextElement.captureName(),
                    Optional.of(new TypeofElement(identifier))  // Add the @typeof constraint
                );
                if (sourceSnapshot != null) {
                    var currentOrigin = sourceSnapshot.origins.get(current);
                    var atomicOrigin = sourceSnapshot.origins.get(current.element());
                    var typeofStart = sourceSnapshot.captures.get(current);
                    var groupOrigin = sourceSnapshot.origins.get(group);
                    var nextOrigin = sourceSnapshot.origins.get(nextElement);
                    if (currentOrigin != null && atomicOrigin != null) {
                        sourceSnapshot.origins.put(fixedCurrent, new UBNFSourceSnapshot.Origin(
                            currentOrigin.span().through(atomicOrigin.span()), UBNFSourceSnapshot.Kind.REWRITTEN));
                    }
                    if (typeofStart != null && groupOrigin != null && nextOrigin != null) {
                        sourceSnapshot.origins.put(fixedNext.typeofConstraint().orElseThrow(),
                            new UBNFSourceSnapshot.Origin(typeofStart.through(groupOrigin.span()),
                                UBNFSourceSnapshot.Kind.REWRITTEN));
                        sourceSnapshot.origins.put(fixedNext, new UBNFSourceSnapshot.Origin(
                            typeofStart.through(nextOrigin.span()), UBNFSourceSnapshot.Kind.REWRITTEN));
                    }
                    var capture = sourceSnapshot.captures.get(nextElement);
                    if (capture != null) sourceSnapshot.captures.put(fixedNext, capture);
                }
                result.add(fixedNext);

                // Skip the GroupElement since we've incorporated it
                i += 3;
            } else {
                result.add(current);
                i++;
            }
        }
        return result;
    }

    /**
     * Extract the identifier from a GroupElement body.
     * The GroupElement contains something like (identifier) which parses to a GroupElement with a body.
     */
    String extractIdentifierFromGroup(GroupElement group) {
        // The group.body() contains a RuleBody with the identifier
        // We need to extract the first identifier from it
        RuleBody body = group.body();
        if (body instanceof SequenceBody seq) {
            for (AnnotatedElement ae : seq.elements()) {
                if (ae.element() instanceof RuleRefElement ref) {
                    return ref.name();
                }
            }
        } else if (body instanceof ChoiceBody choice) {
            for (SequenceBody seq : choice.alternatives()) {
                for (AnnotatedElement ae : seq.elements()) {
                    if (ae.element() instanceof RuleRefElement ref) {
                        return ref.name();
                    }
                }
            }
        }
        return "";
    }

    AnnotatedElement toAnnotatedElement(Token token) {
        return bind(mapAnnotatedElement(token), token);
    }

    private AnnotatedElement mapAnnotatedElement(Token token) {
        // AtomicElementParser のトークンを直接取得する（SeparatedByParser 内の AtomicElement と混同しないため）
        List<Token> baseAtomicTokens = findDescendants(token, UBNFParsers.AtomicElementParser.class);
        AtomicElement baseElement = baseAtomicTokens.isEmpty()
            ? new RuleRefElement("?")
            : toAtomicElement(baseAtomicTokens.get(0));

        // Postfix quantifier: '+' → OneOrMoreElement, '?' → OptionalElement, '*' → RepeatElement
        List<Token> postfixTokens = findAtElementLevel(token, UBNFParsers.PostfixQuantifierParser.class);
        // Bounded quantifier: {n} / {n,m} / {n,} → BoundedRepeatElement
        List<Token> boundedTokens = findAtElementLevel(token, UBNFParsers.BoundedQuantifierParser.class);
        // Separated: % sep → SeparatedElement
        List<Token> separatedTokens = findAtElementLevel(token, UBNFParsers.SeparatedByParser.class);
        AtomicElement element;
        if (!postfixTokens.isEmpty()) {
            String postfix = postfixTokens.get(0).source.toString().trim();
            element = "+".equals(postfix)
                ? new OneOrMoreElement(baseElement)
                : "*".equals(postfix)
                    ? new RepeatElement(wrapElementInSequenceBody(baseElement))
                    : new OptionalElement(wrapElementInSequenceBody(baseElement));
            extend(element, baseElement, postfixTokens.get(0));
        } else if (!boundedTokens.isEmpty()) {
            element = parseBoundedRepeat(boundedTokens.get(0), baseElement, baseAtomicTokens.get(0));
        } else if (!separatedTokens.isEmpty()) {
            List<Token> sepAtomicTokens = findDescendants(
                separatedTokens.get(0), UBNFParsers.AtomicElementParser.class);
            AtomicElement separator = sepAtomicTokens.isEmpty()
                ? new RuleRefElement("ERROR_NO_SEPARATOR")
                : toAtomicElement(sepAtomicTokens.get(0));
            element = new SeparatedElement(baseElement, separator);
            extend(element, baseElement, separatedTokens.get(0));
        } else {
            element = baseElement;
        }

        Optional<String> captureName = findCaptureNameInAnnotatedElement(token);
        Optional<TypeofElement> typeofConstraint = findTypeofConstraintInAnnotatedElement(token);

        AnnotatedElement annotated = new AnnotatedElement(element, captureName, typeofConstraint);
        if (sourceSnapshot != null && captureName.isPresent()) {
            findCaptureSpan(token).ifPresent(span -> sourceSnapshot.captures.put(annotated, span));
        }
        return annotated;
    }

    private RuleBody wrapElementInSequenceBody(AtomicElement element) {
        AnnotatedElement ae = synthetic(
            new AnnotatedElement(element, Optional.empty(), Optional.empty()), element);
        return synthetic(new SequenceBody(List.of(ae)), element);
    }

    /**
     * Parses a BoundedQuantifierParser token and wraps baseElement in a BoundedRepeatElement.
     * Handles: {n}  {n,m}  {n,}
     */
    private BoundedRepeatElement parseBoundedRepeat(Token boundedToken, AtomicElement baseElement, Token baseToken) {
        // Read recognized digit runs, never trivia (which may itself contain digits or commas).
        List<Token> numbers = findDescendants(boundedToken, org.unlaxer.parser.combinator.OneOrMore.class);
        int min = BoundedQuantifiers.bound(numbers.get(0).source.toString());
        boolean hasComma = !findDescendants(boundedToken, org.unlaxer.parser.posix.CommaParser.class).isEmpty();
        int max = numbers.size() > 1 ? BoundedQuantifiers.bound(numbers.get(1).source.toString())
            : hasComma ? BoundedRepeatElement.UNBOUNDED : min;
        var repeat = extend(new BoundedRepeatElement(baseElement, min, max), baseElement, boundedToken);
        if (BoundedQuantifiers.overflow(repeat)) {
            // Only invalid bounds need extra origins on the position-free parse path.
            var positions = sourceSnapshot != null ? sourceSnapshot
                : new UBNFSourceSnapshot.Builder(boundedToken.source.root().toString());
            var span = positions.tokenSpan(baseToken).orElseThrow()
                .through(positions.tokenSpan(boundedToken).orElseThrow());
            BoundedQuantifiers.remember(repeat, span);
        }
        return repeat;
    }

    Optional<String> findCaptureNameInAnnotatedElement(Token token) {
        // AnnotatedElementParser 内の直接子トークンを走査して
        // AtSignParser の次にある IdentifierParser を見つける
        boolean foundAtSign = false;
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == UBNFParsers.AtSignParser.class) {
                foundAtSign = true;
            } else if (foundAtSign && child.parser.getClass() == UBNFParsers.IdentifierParser.class) {
                return Optional.of(child.source.toString().trim());
            }
        }
        // 直接子に見つからない場合は Optional 子コンテナ内を探す
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() != UBNFParsers.AtSignParser.class
                && false == isAtomicElementParser(child.parser.getClass())) {
                Optional<String> found = findCaptureNameInAnnotatedElement(child);
                if (found.isPresent()) {
                    return found;
                }
            }
        }
        return Optional.empty();
    }

    Optional<TypeofElement> findTypeofConstraintInAnnotatedElement(Token token) {
        // AnnotatedElementParser のプレフィックス Optional 内の TypeofElementParser を探す
        List<Token> typeofTokens = findAtElementLevel(token, UBNFParsers.TypeofElementParser.class);
        if (typeofTokens.isEmpty()) return Optional.empty();
        Token typeofToken = typeofTokens.get(0);
        List<Token> identifiers = findDescendants(typeofToken, UBNFParsers.IdentifierParser.class);
        String refCapture = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return Optional.of(bind(new TypeofElement(refCapture), typeofToken));
    }

    private Optional<UBNFSourceSnapshot.Span> findCaptureSpan(Token token) {
        Token atSign = null;
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == UBNFParsers.AtSignParser.class) atSign = child;
            else if (atSign != null && child.parser.getClass() == UBNFParsers.IdentifierParser.class) {
                var start = sourceSnapshot.tokenSpan(atSign);
                var end = sourceSnapshot.tokenSpan(child);
                if (start.isPresent() && end.isPresent()) return Optional.of(start.get().through(end.get()));
            }
        }
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() != UBNFParsers.AtSignParser.class
                    && !isAtomicElementParser(child.parser.getClass())) {
                var found = findCaptureSpan(child);
                if (found.isPresent()) return found;
            }
        }
        return Optional.empty();
    }

    AtomicElement toAtomicElement(Token token) {
        return bind(mapAtomicElement(token), token);
    }

    private AtomicElement mapAtomicElement(Token token) {
        var parameterizedCalls = findAtElementLevel(token, UBNFParsers.ParameterizedCallElementParser.class);
        if (!parameterizedCalls.isEmpty()) {
            Token call = parameterizedCalls.get(0);
            String name = findDescendants(call, UBNFParsers.ParameterizedRuleNameParser.class).get(0).source.toString().trim();
            List<RuleBody> args = new ArrayList<>();
            for (Token argument : findDescendants(call, UBNFParsers.ChoiceBodyParser.class)) args.add(toChoiceBody(argument));
            calls.add(new ParameterizedRules.Call(name, List.copyOf(args)));
            return new RuleRefElement(ParameterizedRules.placeholder(calls.size() - 1));
        }
        var captures = findAtElementLevel(token, UBNFParsers.OwnedCaptureElementParser.class);
        if (!captures.isEmpty()) {
            Token call = captures.get(0);
            String name = findAtElementLevel(call, UBNFParsers.IdentifierParser.class).get(0).source.toString().trim();
            var bodies = findDescendants(call, UBNFParsers.ChoiceBodyParser.class);
            return new OwnedCaptureElement(name, toChoiceBody(bodies.get(0)));
        }
        var replays = findAtElementLevel(token, UBNFParsers.ReplayElementParser.class);
        if (!replays.isEmpty()) {
            String name = findAtElementLevel(replays.get(0), UBNFParsers.IdentifierParser.class).get(0).source.toString().trim();
            return new ReplayElement(name);
        }
        var scopes = findAtElementLevel(token, UBNFParsers.CaptureScopeElementParser.class);
        if (!scopes.isEmpty()) {
            var bodies = findDescendants(scopes.get(0), UBNFParsers.ChoiceBodyParser.class);
            return new CaptureScopeElement(toChoiceBody(bodies.get(0)));
        }
        var commits = findAtElementLevel(token, UBNFParsers.CommitElementParser.class);
        if (!commits.isEmpty()) {
            Token call = commits.get(0);
            var bodies = findDescendants(call, UBNFParsers.ChoiceBodyParser.class);
            var messages = findOutsideBodies(call, SingleQuotedParser.class);
            return new UBNFAST.CommitElement(toChoiceBody(bodies.get(0)), messages.isEmpty()
                ? Optional.empty() : Optional.of(stripQuotes(messages.get(0).source.toString().trim())));
        }
        var labels = findAtElementLevel(token, UBNFParsers.LabelElementParser.class);
        if (!labels.isEmpty()) {
            Token call = labels.get(0);
            String label = findOutsideBodies(call, UBNFParsers.IdentifierParser.class).get(0).source.toString().trim();
            var bodies = findDescendants(call, UBNFParsers.ChoiceBodyParser.class);
            return new UBNFAST.LabelElement(label, toChoiceBody(bodies.get(0)));
        }
        var catches = findAtElementLevel(token, UBNFParsers.CatchElementParser.class);
        if (!catches.isEmpty()) {
            Token call = catches.get(0);
            var bodies = findDescendants(call, UBNFParsers.ChoiceBodyParser.class);
            List<String> names = findOutsideBodies(call, UBNFParsers.IdentifierParser.class).stream()
                .map(name -> name.source.toString().trim()).toList();
            // Each synthetic operand group shares its body's source span.
            return new UBNFAST.CatchElement(bind(new GroupElement(toChoiceBody(bodies.get(0))), bodies.get(0)),
                bind(new GroupElement(toChoiceBody(bodies.get(1))), bodies.get(1)), names);
        }
        // GroupElement
        List<Token> groupTokens = findAtElementLevel(token, UBNFParsers.GroupElementParser.class);
        if (false == groupTokens.isEmpty()) {
            List<Token> bodyTokens = findDescendants(groupTokens.get(0), UBNFParsers.ChoiceBodyParser.class);
            RuleBody body = bodyTokens.isEmpty() ? new SequenceBody(List.of()) : toChoiceBody(bodyTokens.get(0));
            return new GroupElement(body);
        }
        // OptionalElement
        List<Token> optTokens = findAtElementLevel(token, UBNFParsers.OptionalElementParser.class);
        if (false == optTokens.isEmpty()) {
            List<Token> bodyTokens = findDescendants(optTokens.get(0), UBNFParsers.ChoiceBodyParser.class);
            RuleBody body = bodyTokens.isEmpty() ? new SequenceBody(List.of()) : toChoiceBody(bodyTokens.get(0));
            return new OptionalElement(body);
        }
        // RepeatElement
        List<Token> repTokens = findAtElementLevel(token, UBNFParsers.RepeatElementParser.class);
        if (false == repTokens.isEmpty()) {
            List<Token> bodyTokens = findDescendants(repTokens.get(0), UBNFParsers.ChoiceBodyParser.class);
            RuleBody body = bodyTokens.isEmpty() ? new SequenceBody(List.of()) : toChoiceBody(bodyTokens.get(0));
            return new RepeatElement(body);
        }
        // ErrorElement
        List<Token> errorTokens = findAtElementLevel(token, UBNFParsers.ErrorElementParser.class);
        if (false == errorTokens.isEmpty()) {
            List<Token> quotedTokens = findDescendants(
                errorTokens.get(0),
                org.unlaxer.parser.elementary.SingleQuotedParser.class
            );
            String message = quotedTokens.isEmpty()
                ? ""
                : stripQuotes(quotedTokens.get(0).source.toString().trim());
            return new ErrorElement(message);
        }
        // TerminalElement
        List<Token> termTokens = findAtElementLevel(token, UBNFParsers.TerminalElementParser.class);
        if (false == termTokens.isEmpty()) {
            List<Token> quotedTokens = findDescendants(
                termTokens.get(0),
                org.unlaxer.parser.elementary.SingleQuotedParser.class
            );
            String value = quotedTokens.isEmpty()
                ? ""
                : stripQuotes(quotedTokens.get(0).source.toString().trim());
            return new TerminalElement(value);
        }
        // QuantifiedRef / RuleRefElement: { namespaceSegment '.' } name (chained dot, e.g. a.b.Value)
        List<Token> quantifiedTokens = findAtElementLevel(token, UBNFParsers.QuantifiedRefParser.class);
        if (false == quantifiedTokens.isEmpty()) {
            List<Token> refTokens = findDescendants(quantifiedTokens.get(0), UBNFParsers.RuleRefElementParser.class);
            if (false == refTokens.isEmpty()) {
                List<Token> identifiers = findDescendants(refTokens.get(0), UBNFParsers.IdentifierParser.class);
                return buildRuleRef(identifiers);
            }
        }
        // AtomicElementParser 直下の IdentifierParser が RuleRef になることもある（フォールバック）
        List<Token> identifiers = findDescendants(token, UBNFParsers.IdentifierParser.class);
        if (false == identifiers.isEmpty()) {
            return new RuleRefElement(identifiers.get(0).source.toString().trim());
        }
        return new RuleRefElement("?");
    }

    /**
     * 収集済みの IDENTIFIER トークン列から RuleRefElement を組み立てる。
     * chained dot（{@code a.b.Value}）に対応するため、最後のトークンを name、
     * それより前のすべてのトークンを '.' 結合したものを namespace とする
     * （Issue #284: 段数を1個に決め打ちしていたバグの修正）。
     */
    private RuleRefElement buildRuleRef(List<Token> identifiers) {
        if (identifiers.size() >= 2) {
            String name = identifiers.get(identifiers.size() - 1).source.toString().trim();
            StringBuilder namespace = new StringBuilder();
            for (int i = 0; i < identifiers.size() - 1; i++) {
                if (i > 0) namespace.append('.');
                namespace.append(identifiers.get(i).source.toString().trim());
            }
            return new RuleRefElement(Optional.of(namespace.toString()), name);
        }
        String name = identifiers.isEmpty() ? "" : identifiers.get(0).source.toString().trim();
        return new RuleRefElement(name);
    }

    /**
     * QuantifiedRef トークンを suffix に応じて適切な AtomicElement に変換する。
     * suffix なし → RuleRefElement
     * '+' → OneOrMoreElement
     * '?' → OptionalElement
     * '*' → RepeatElement
     * '{n,m}' → BoundedRepeatElement
     * '%' sep → SeparatedElement
     */
    AtomicElement toQuantifiedRef(Token token) {
        return bind(mapQuantifiedRef(token), token);
    }

    private AtomicElement mapQuantifiedRef(Token token) {
        // ベース: RuleRefElement (namespace + name)。namespace は最後のセグメントより前の
        // すべてのセグメントを '.' 結合したもの（chained dot, 例: a.b.Value → namespace=a.b, name=Value）。
        List<Token> refTokens = findDescendants(token, UBNFParsers.RuleRefElementParser.class);
        RuleRefElement base;
        if (false == refTokens.isEmpty()) {
            List<Token> identifiers = findDescendants(refTokens.get(0), UBNFParsers.IdentifierParser.class);
            base = buildRuleRef(identifiers);
        } else {
            base = new RuleRefElement("?");
        }

        // PostfixQuantifier suffix
        List<Token> postfixTokens = findDescendants(token, UBNFParsers.PostfixQuantifierParser.class);
        if (false == postfixTokens.isEmpty()) {
            String postfix = postfixTokens.get(0).source.toString().trim();
            return "+".equals(postfix)
                ? new OneOrMoreElement(base)
                : "*".equals(postfix)
                    ? new RepeatElement(wrapElementInSequenceBody(base))
                    : new OptionalElement(wrapElementInSequenceBody(base));
        }

        // BoundedQuantifier suffix
        List<Token> boundedTokens = findDescendants(token, UBNFParsers.BoundedQuantifierParser.class);
        if (false == boundedTokens.isEmpty()) {
            return parseBoundedRepeat(boundedTokens.get(0), base, refTokens.get(0));
        }

        // SeparatedBy suffix
        List<Token> separatedTokens = findDescendants(token, UBNFParsers.SeparatedByParser.class);
        if (false == separatedTokens.isEmpty()) {
            List<Token> sepAtomicTokens = findDescendants(
                separatedTokens.get(0), UBNFParsers.AtomicElementParser.class);
            AtomicElement separator = sepAtomicTokens.isEmpty()
                ? new RuleRefElement("ERROR_NO_SEPARATOR")
                : toAtomicElement(sepAtomicTokens.get(0));
            return new SeparatedElement(base, separator);
        }

        return base;
    }

    // =========================================================================
    // ユーティリティ
    // =========================================================================

    /**
     * 指定パーサークラスの子孫 Token を深さ優先で探す。
     * 一致した Token が見つかった場合はそのノード内部には入らない（shallow）。
     */
    static List<Token> findDescendants(Token token, Class<? extends Parser> parserClass) {
        List<Token> results = new ArrayList<>();
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == parserClass) {
                results.add(child);
            } else {
                results.addAll(findDescendants(child, parserClass));
            }
        }
        return results;
    }

    /** Search a builtin call's own arguments, never inside its rule bodies. */
    private static List<Token> findOutsideBodies(Token token, Class<? extends Parser> parserClass) {
        List<Token> results = new ArrayList<>();
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == parserClass) results.add(child);
            else if (child.parser.getClass() != UBNFParsers.ChoiceBodyParser.class
                && child.parser.getClass() != UBNFParsers.RuleBodyParser.class) {
                results.addAll(findOutsideBodies(child, parserClass));
            }
        }
        return results;
    }

    /** Search the current element, never stealing syntax from a nested group/quantifier. */
    private static List<Token> findAtElementLevel(Token token, Class<? extends Parser> parserClass) {
        List<Token> results = new ArrayList<>();
        for (Token child : token.filteredChildren) {
            if (child.parser.getClass() == parserClass) results.add(child);
            else if (!isAtomicElementParser(child.parser.getClass())
                && child.parser.getClass() != UBNFParsers.ErrorElementParser.class) {
                results.addAll(findAtElementLevel(child, parserClass));
            }
        }
        return results;
    }

    /**
     * CHAR_RANGE の境界を、切り捨てずに現行の BMP char 型へ変換する。
     */
    private static int classBoundary(Token literal) {
        try { return CodePointEscapes.boundary(decodeClassLiteral(literal)); }
        catch (IllegalArgumentException error) {
            if (error.getMessage().contains(" at code points [")) { throw error; }
            throw classLiteralError(error, literal);
        }
    }

    private static String decodeClassLiteral(Token literal) {
        try { return CodePointEscapes.decode(literal.source.toString()); }
        catch (IllegalArgumentException error) { throw classLiteralError(error, literal); }
    }

    private static IllegalArgumentException classLiteralError(IllegalArgumentException error, Token literal) {
        int start = literal.source.offsetFromRoot().value();
        int end = start + literal.source.codePointLength().value();
        return classLiteralError(error, literal.source.root().toString(), start, end);
    }

    private static IllegalArgumentException classLiteralError(IllegalArgumentException error, String source, int start, int end) {
        String prefix = source.substring(0, source.offsetByCodePoints(0, start));
        int line = 1, column = 1;
        boolean carriageReturn = false;
        for (int codePoint : prefix.codePoints().toArray()) {
            if (codePoint == '\r') { line++; column = 1; }
            else if (codePoint == '\n') { if (false == carriageReturn) { line++; } column = 1; }
            else { column++; }
            carriageReturn = codePoint == '\r';
        }
        return new IllegalArgumentException(error.getMessage() + " at code points [" + start + "," + end
            + "), line " + line + ", column " + column, error);
    }

    private static char charRangeBoundary(String name, String side, String value) {
        if (value.length() != 1 || Character.isSurrogate(value.charAt(0))) {
            throw new IllegalArgumentException("CHAR_RANGE token " + name + " " + side
                + " must be one non-surrogate BMP character");
        }
        return value.charAt(0);
    }

    /** トークン内の最初の SingleQuotedParser 子孫からクォートを除去して値を返す。 */
    private static String extractQuotedValue(Token token) {
        List<Token> quotedTokens = findDescendants(
            token, org.unlaxer.parser.elementary.SingleQuotedParser.class);
        return quotedTokens.isEmpty()
            ? ""
            : stripQuotes(quotedTokens.get(0).source.toString().trim());
    }

    /**
     * シングルクォートを除き、UBNF エスケープシーケンスを処理した文字列値を返す。
     * 例: "'hello\\nworld'" → "hello\nworld"（実際の改行文字）
     * サポートするエスケープ: \n \t \r \\ \'
     */
    static String stripQuotes(String quoted) {
        String inner;
        if (quoted.length() >= 2
            && '\'' == quoted.charAt(0)
            && '\'' == quoted.charAt(quoted.length() - 1)) {
            inner = quoted.substring(1, quoted.length() - 1);
        } else {
            inner = quoted;
        }
        return processEscapes(inner);
    }

    /**
     * UBNF リテラル内のエスケープシーケンスを実際の文字に変換する。
     * \n → 改行、\t → タブ、\r → CR、\\ → バックスラッシュ、\' → シングルクォート
     */
    public static String processEscapes(String s) {
        if (!s.contains("\\")) {
            return s; // fast path: エスケープなし
        }
        StringBuilder sb = new StringBuilder(s.length());
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '\\' && i + 1 < s.length()) {
                char next = s.charAt(i + 1);
                switch (next) {
                    case 'n'  -> { sb.append('\n'); i++; }
                    case 't'  -> { sb.append('\t'); i++; }
                    case 'r'  -> { sb.append('\r'); i++; }
                    case '\\' -> { sb.append('\\'); i++; }
                    case '\'' -> { sb.append('\''); i++; }
                    default   -> sb.append(c);
                }
            } else {
                sb.append(c);
            }
        }
        return sb.toString();
    }

    private static boolean isAtomicElementParser(Class<?> clazz) {
        return clazz == UBNFParsers.OwnedCaptureElementParser.class
            || clazz == UBNFParsers.ParameterizedCallElementParser.class
            || clazz == UBNFParsers.ReplayElementParser.class
            || clazz == UBNFParsers.CaptureScopeElementParser.class
            || clazz == UBNFParsers.CommitElementParser.class
            || clazz == UBNFParsers.LabelElementParser.class
            || clazz == UBNFParsers.CatchElementParser.class
            || clazz == UBNFParsers.GroupElementParser.class
            || clazz == UBNFParsers.OptionalElementParser.class
            || clazz == UBNFParsers.RepeatElementParser.class
            || clazz == UBNFParsers.TerminalElementParser.class
            || clazz == UBNFParsers.RuleRefElementParser.class;
    }
}
