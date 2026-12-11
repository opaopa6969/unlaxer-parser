package org.unlaxer.dsl.bootstrap.generated;

import org.unlaxer.Token;
import org.unlaxer.dsl.runtime.ScopeTree;
import org.unlaxer.parser.Parser;

public class UBNFParsers {
    public static Parser getRootParser() {
        return org.unlaxer.dsl.bootstrap.UBNFParsers.getRootParser();
    }

    /**
     * Empty: the bootstrap parser carries no scope annotations, and the authoring server resolves
     * rules and tokens itself ({@code UBNFLanguageServerExt}).
     */
    public static ScopeTree scopeTree(Token root) {
        return ScopeTree.of(root, parser -> null, (token, names) -> java.util.List.of());
    }
}
