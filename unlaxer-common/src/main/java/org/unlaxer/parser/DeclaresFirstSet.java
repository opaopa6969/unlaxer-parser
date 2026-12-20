package org.unlaxer.parser;

/**
 * A terminal with its own {@code parse} that can state which code points a match starts with, so
 * that {@link FirstSets} does not have to treat it as unknown (#262).
 *
 * <p>The answer must hold for every match this parser can make, in any context: a code point it
 * leaves out is proof that the parser fails there. It has to be {@link FirstSet#isNullable nullable}
 * when the parser can succeed without consuming anything. When in doubt, return
 * {@link FirstSet#UNKNOWN}. The result is cached, so it must not change.
 */
public interface DeclaresFirstSet {

  FirstSet declaredFirstSet();
}
