package org.unlaxer.parser.combinator;

import java.util.function.Predicate;

import org.unlaxer.Name;
import org.unlaxer.Parsed;
import org.unlaxer.Parsed.Status;
import org.unlaxer.Token;
import org.unlaxer.TokenKind;
import org.unlaxer.context.ParseContext;
import org.unlaxer.parser.Parser;

public class PredicateAnyMatchForParsedParser extends ConstructedSingleChildParser {
	
	Predicate<Token> predicate;

	public PredicateAnyMatchForParsedParser(Name name, Parser child , Predicate<Token> predicate ) {
		super(name, child);
		this.predicate = predicate;
	}

	public PredicateAnyMatchForParsedParser(Parser child , Predicate<Token> predicate) {
		super(child);
		this.predicate = predicate;
	}
	
	@Override
	public Parsed parse(ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
		parseContext.enterParserCall();
		try {
		
			parseContext.startParse(this, parseContext, tokenKind, invertMatch);
			// A rejected parse takes nothing: what the child consumed and recorded is rolled back (#851).
			parseContext.beginPreservingMatched(BOUNDARY);
			Parsed parsed = getChild().parse(parseContext,tokenKind , invertMatch);
			if(parsed.status == Status.succeeded
				&& false == parsed.getRootToken().flatten().stream().anyMatch(predicate)) {
				parsed = parsed.negate();
			}
			// End the parse first, so that a rejection is reported where the child ended.
			parseContext.endParse(this , parsed, parseContext, tokenKind, invertMatch);
			if(parsed.isFailed()) {
				parseContext.rollback(BOUNDARY);
			}else {
				parseContext.commit(BOUNDARY, tokenKind);
			}
			return parsed;
		} catch (RuntimeException | Error failure) {
			parseContext.failParserCall(failure);
			throw failure;
		} finally {
			parseContext.leaveParserCall();
		}
	}

	private static final Parser BOUNDARY = new Boundary();

	/** Transaction owner only: committing this parser itself would add a collector token. */
	private static final class Boundary extends NoneChildParser {
		private static final long serialVersionUID = 1L;
		@Override public Parser createParser() { return this; }
		@Override public Parsed parse(ParseContext parseContext, TokenKind tokenKind, boolean invertMatch) {
			throw new UnsupportedOperationException("internal predicate transaction boundary");
		}
	}
}
