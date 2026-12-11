package org.unlaxer;

import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.Optional;
import java.util.Set;
import java.util.function.Predicate;
import java.util.stream.Stream;

import org.unlaxer.parser.Parser;
import org.unlaxer.parser.Parsers;

public interface ParserFinderToChild extends ParserHierarchy{
	
	public default Optional<Parser> findFirstToChild(Predicate<Parser> predicate) {
		return findToChild(predicate).findFirst();
	}
	
	public default Stream<Parser> findToChild(Predicate<Parser> predicate) {
		Parsers flatten = flatten(RecursiveMode.childrenOnly);
		return flatten.stream().filter(predicate);
	}
	
	public default Parsers flatten(){
		return flatten(RecursiveMode.containsRoot);
	}
	
	/**
	 * This parser and its descendants, or only its descendants, each once and parents first. A
	 * recursive grammar may reach this parser again, which does not make it its own descendant.
	 */
	public default Parsers flatten(RecursiveMode recursiveMode){
		Parsers list = new Parsers();
		flatten(getThisParser(), Collections.newSetFromMap(new IdentityHashMap<>()), list);
		if(false == recursiveMode.isContainsRoot()){
			list.remove(0);
		}
		return list;
	}

	private static void flatten(Parser node, Set<Parser> visited, Parsers list){
		// A wrapper may stand for its child (ASTNode).
		Parser parser = node.getThisParser();
		if(false == visited.add(parser)){
			return;
		}
		list.add(parser);
		for(Parser child : parser.getChildren()){
			flatten(child, visited, list);
		}
	}
}