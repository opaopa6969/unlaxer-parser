package org.unlaxer.dsl.codegen;

import static org.junit.Assert.*;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import org.junit.Test;
import org.unlaxer.dsl.bootstrap.LexicalCompiler;
import org.unlaxer.dsl.bootstrap.UBNFMapper;
import org.unlaxer.dsl.runtime.LexicalExpression;

/** #1213: 同じ文法・入力で、十分に温めた旧境界と新境界を比較する。 */
public class XidScalarScalingTest {
    @Test public void warmedBoundaryScaling() throws Exception {
        String grammar = Files.readString(Path.of("../spec-corpus/xid-identifier/boundary-scaling.ubnf"));
        String[] inputs = {"if".repeat(3999) + "ab", "if".repeat(7999) + "ab"};
        StringBuilder report = new StringBuilder("境界\t8000字_ns\t16000字_ns\t比\n");
        for (String boundary : new String[]{"XID_IDENTIFIER", "XID_CONTINUE"}) {
            var parsed = UBNFMapper.parse(grammar.replace("XID_CONTINUE", boundary)).grammars().get(0);
            var word = LexicalCompiler.compile(parsed).get("WORD");
            // 短い同形の入力で呼出し回数を確保し、その後に実測サイズでも温める。
            String shortInput = "if".repeat(63) + "ab";
            for (int i = 0; i < 12000; i++) assertEquals(shortInput.length(), word.match(shortInput, 0));
            long until = System.nanoTime() + 2_000_000_000L;
            do { for (String input : inputs) assertEquals(input.length(), word.match(input, 0)); }
            while (System.nanoTime() < until);
            double[][] samples = new double[2][9];
            for (int sample = 0; sample < 9; sample++) {
                // 長短の順序を交互に変え、各標本を 100ms 以上にする。
                for (int turn = 0; turn < 2; turn++) {
                    int size = (sample + turn) % 2;
                    samples[size][sample] = sample(word, inputs[size]);
                }
            }
            Arrays.sort(samples[0]); Arrays.sort(samples[1]);
            double small = samples[0][4], large = samples[1][4], ratio = large / small;
            report.append(boundary).append('\t').append(small).append('\t').append(large).append('\t').append(ratio).append('\n');
            if (boundary.equals("XID_CONTINUE")) assertTrue("8000→16000字の比: " + ratio, ratio <= 3.0);
        }
        Files.createDirectories(Path.of("target"));
        Files.writeString(Path.of("target/xid-scalar-scaling.tsv"), report);
        System.out.print(report);
    }
    private static double sample(LexicalExpression word, String input) {
        long start = System.nanoTime(), elapsed;
        int count = 0;
        do {
            assertEquals(input.length(), word.match(input, 0));
            count++;
            elapsed = System.nanoTime() - start;
        } while (elapsed < 100_000_000L);
        return (double) elapsed / count;
    }
}
