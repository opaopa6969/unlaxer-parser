package org.unlaxer.dsl.codegen;

import java.util.List;
import java.util.Objects;
import java.util.HashSet;

import org.unlaxer.dsl.bootstrap.UBNFAST.GrammarDecl;
import org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryAnnotation;
import org.unlaxer.dsl.bootstrap.UBNFAST.RecoveryMode;
import org.unlaxer.dsl.bootstrap.UBNFAST.RuleDecl;

/** Shared conservative FOLLOW-token heuristic for generated recovery wrappers. */
public final class RecoverySupport {
    /** {@code @recovery(sync='...')} whose entries are all blank; it used to fall back to ";" silently (#1212). */
    static final String EMPTY_SYNC = "E-ANNOTATION-RECOVERY-SYNC";

    private RecoverySupport() {}

    static boolean hasEmptySync(RuleDecl rule) {
        return rule.annotations().stream().anyMatch(annotation ->
            annotation instanceof RecoveryAnnotation recovery && isEmptySync(recovery));
    }

    private static boolean isEmptySync(RecoveryAnnotation recovery) {
        return recovery.mode() == RecoveryMode.SYNC && recovery.syncTokens().isEmpty();
    }

    static String emptySyncMessage(String ruleName) {
        return "rule " + ruleName + " uses @recovery(sync=...) without a sync token";
    }

    /** The written sync tokens. Emitters called without the validator reject an empty list here. */
    public static List<String> syncTokens(String ruleName, RecoveryAnnotation recovery) {
        if (isEmptySync(recovery)) {
            throw new IllegalArgumentException(EMPTY_SYNC + ": " + emptySyncMessage(ruleName));
        }
        return recovery.syncTokens();
    }

    /** Returns the current Java generator's ordered, direct-reference FOLLOW candidates. */
    public static List<String> followTokens(GrammarDecl grammar, String ruleName) {
        Objects.requireNonNull(grammar, "grammar");
        Objects.requireNonNull(ruleName, "ruleName");
        return List.copyOf(ParserRuleEmitter.computeFollowTokens(
            new ParserGenerator.GenContext(grammar), ruleName));
    }

    /** Keeps annotation order, but rejects tokens the runtime cannot use safely. */
    public static List<String> validateSyncTokens(List<String> tokens) {
        Objects.requireNonNull(tokens, "tokens");
        var seen = new HashSet<String>();
        for (String token : tokens) {
            if (token == null || token.isEmpty()) {
                throw new IllegalArgumentException("recovery sync token must not be empty");
            }
            if (!seen.add(token)) {
                throw new IllegalArgumentException("duplicate recovery sync token: " + token);
            }
        }
        return List.copyOf(tokens);
    }
}
