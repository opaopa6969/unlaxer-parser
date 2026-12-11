package org.unlaxer.dsl.runtime;

import java.util.ArrayList;
import java.util.List;

/** LSP-encoded semantic-token groups of generated servers: delta edits and range selection. */
public final class SemanticTokenData {
    private SemanticTokenData() {}

    /** Replace {@code deleteCount} integers of the previous data at {@code start} with {@code data}. */
    public record Edit(int start, int deleteCount, List<Integer> data) {}

    /** At most one edit, on whole five-integer groups, turning {@code previous} into {@code current}. */
    public static List<Edit> delta(List<Integer> previous, List<Integer> current) {
        int shared = Math.min(previous.size(), current.size()) / 5;
        int prefix = 0;
        while (prefix < shared && group(previous, prefix).equals(group(current, prefix))) prefix++;
        int suffix = 0, before = previous.size() / 5, after = current.size() / 5;
        while (suffix < shared - prefix && group(previous, before - suffix - 1).equals(group(current, after - suffix - 1))) suffix++;
        if (before == prefix + suffix && after == before) return List.of();
        return List.of(new Edit(prefix * 5, (before - prefix - suffix) * 5, List.copyOf(current.subList(prefix * 5, (after - suffix) * 5))));
    }

    private static List<Integer> group(List<Integer> data, int index) {
        return data.subList(index * 5, index * 5 + 5);
    }

    /** Tokens intersecting a range, re-encoded. Positions past a line or the document are clamped; a reversed range is empty. */
    public static List<Integer> range(String content, List<Integer> data, int startLine, int startCharacter, int endLine, int endCharacter) {
        List<Integer> starts = new ArrayList<>(List.of(0)), ends = new ArrayList<>();
        for (int index = 0; index < content.length(); index++) {
            char unit = content.charAt(index);
            if (unit != '\r' && unit != '\n') continue;
            ends.add(index);
            if (unit == '\r' && index + 1 < content.length() && content.charAt(index + 1) == '\n') index++;
            starts.add(index + 1);
        }
        ends.add(content.length());
        long from = offset(starts, ends, startLine, startCharacter), to = offset(starts, ends, endLine, endCharacter);
        var result = new ArrayList<Integer>();
        int line = 0, character = 0, previousLine = 0, previousCharacter = 0;
        for (int index = 0; index < data.size(); index += 5) {
            int lines = data.get(index);
            line += lines;
            character = lines == 0 ? character + data.get(index + 1) : data.get(index + 1);
            long start = (long) starts.get(line) + character;
            if (start >= to || start + data.get(index + 2) <= from) continue;
            result.add(line - previousLine);
            result.add(line == previousLine ? character - previousCharacter : character);
            result.addAll(data.subList(index + 2, index + 5));
            previousLine = line;
            previousCharacter = character;
        }
        return result;
    }

    private static long offset(List<Integer> starts, List<Integer> ends, int line, int character) {
        if (line < 0 || character < 0) throw new IllegalArgumentException("negative position");
        int last = ends.size() - 1;
        return line > last ? ends.get(last) : Math.min((long) starts.get(line) + character, ends.get(line));
    }
}
