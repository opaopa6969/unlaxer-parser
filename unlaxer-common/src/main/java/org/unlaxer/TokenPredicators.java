package org.unlaxer;

import java.util.function.Predicate;

import org.unlaxer.parser.Parser;

public class TokenPredicators{
	
	public final static Predicate<Token> parserImplements(Class<?>... interfaceClasses){
		return token->{
			for (Class<?> interfaceClass : interfaceClasses) {
				
				if(interfaceClass.isAssignableFrom(token.parser.getClass())) {
					return true;
				}
			}
			return false;
		};
	}
	
	@SafeVarargs
	public final static Predicate<Token> parsers(Class<? extends Parser>... parserClasses){
		return token->{
			for (Class<? extends Parser> parserClass : parserClasses) {
				
				if(token.parser.getClass() == parserClass) {
					return true;
				}
			}
			return false;
		};
	}
	
	public final static Predicate<Token> parsersMatchWithClass(Parser... parsers){
		return token->{
			for (Parser parser: parsers) {
				
				if(token.parser.getClass() == parser.getClass()) {
					return true;
				}
			}
			return false;
		};
	}
	
	public final static Predicate<Token> noMatch(){
		return token-> false;
	}

	public final static Predicate<Token> allMatch(){
		return token-> true;
	}
	
	public final static Predicate<Token> afterToken(Token targetToken){
		return token-> range(targetToken).smallerThan(range(token));
	}
	
	public final static Predicate<Token> beforeToken(Token targetToken){
		return token-> range(targetToken).biggerThan(range(token));
	}
	
	public final static Predicate<Token> relation(Token targetToken , RangesRelation rangesRelation){
		return token-> range(targetToken).relation(range(token)) == rangesRelation;
	}
	
	/** Where the token is in the root source: the cursorRange of a sub source starts at 0. (#851) */
	private static Range range(Token token) {
		Source source = token.getSource();
		int start = source.offsetFromRoot().value();
		return new Range(start , start + source.codePointLength().value());
	}
	
	public final static Predicate<Token> hasTag(Tag tag){
		return token-> token.parser.hasTag(tag);
	}
	
	public final static Predicate<Token> hasTagInParent(Tag tag){
		return token-> token.parser.getParent()
				.map(_parent->_parent.hasTag(tag)).orElse(false);
	}
	
	public final static Predicate<Token> pathEndsWith(String path){
		return token-> token.parser.getPath().endsWith(path);
	}
	
	public final static Predicate<Token> parentPathEndsWith(String path){
		return token-> token.parser.getParentPath().endsWith(path);
	}
}