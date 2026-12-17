package org.unlaxer.dsl;

import java.io.IOException;
import java.io.PrintStream;
import java.net.InetAddress;
import java.nio.file.Files;
import java.nio.file.Path;

/** CLI for the analysis service. */
final class ServeCommand {
    private static final String USAGE =
        "Usage: unlaxer serve (--stdio | --http <port> [--bind <address>]) [--output-root <directory>]";

    private ServeCommand() {}

    static int run(String[] args, PrintStream out, PrintStream err) {
        if (args.length == 2 && args[1].equals("--help")) {
            out.println(USAGE);
            return CodegenMain.EXIT_OK;
        }
        // The mode comes first; each option after it at most once, in any order.
        boolean stdio = args.length >= 2 && args[1].equals("--stdio");
        boolean http = args.length >= 3 && args[1].equals("--http") && args[2].matches("[0-9]{1,5}")
            && Integer.parseInt(args[2]) <= 65535;
        if (!stdio && !http) return usage(err);
        String bind = null;
        String directory = null;
        for (int index = stdio ? 2 : 3; index < args.length; index += 2) {
            if (index + 1 == args.length || args[index + 1].isEmpty()) return usage(err);
            if (args[index].equals("--bind") && http && bind == null) bind = args[index + 1];
            else if (args[index].equals("--output-root") && directory == null) directory = args[index + 1];
            else return usage(err);
        }
        // An address literal only: a host name would be looked up, and could mean another machine.
        byte[] address = bind == null ? new byte[] {127, 0, 0, 1} : address(bind);
        if (address == null) {
            err.println("bind address must be an IP address literal: " + bind);
            return CodegenMain.EXIT_CLI_ERROR;
        }
        Path root = null;
        // The only directory a request may write into is chosen here, by the operator (#1117).
        if (directory != null) {
            Path given = Path.of(directory);
            if (!Files.isDirectory(given)) {
                err.println("output root must be an existing directory: " + directory);
                return CodegenMain.EXIT_CLI_ERROR;
            }
            try {
                root = given.toRealPath();
            } catch (IOException error) {
                err.println("I/O error: " + error.getMessage());
                return CodegenMain.EXIT_GENERATION_ERROR;
            }
        }
        try {
            if (stdio) {
                AnalysisService.stdio(System.in, out, root);
            } else {
                // Java binds 0.0.0.0 as the dual-stack ::, which also takes IPv6; Rust takes IPv4 only.
                // Read once, when the JDK's network library loads: nothing in the CLI loads it earlier.
                if (address.length == 4) System.setProperty("java.net.preferIPv4Stack", "true");
                // The server's own threads keep the process alive after this returns.
                AnalysisService.http(InetAddress.getByAddress(address), Integer.parseInt(args[2]), out, root);
            }
            return CodegenMain.EXIT_OK;
        } catch (IOException error) {
            err.println("I/O error: " + error.getMessage());
            return CodegenMain.EXIT_GENERATION_ERROR;
        }
    }

    private static int usage(PrintStream err) {
        err.println(USAGE);
        return CodegenMain.EXIT_CLI_ERROR;
    }

    /**
     * The bytes of an IPv4 or IPv6 address literal, or null. Accepts what Rust's {@code IpAddr}
     * parses, except IPv4-mapped IPv6 addresses, which Java would bind as IPv4 (#1117).
     */
    static byte[] address(String text) {
        byte[] ipv4 = ipv4(text);
        if (ipv4 != null) return ipv4;
        byte[] ipv6 = ipv6(text);
        if (ipv6 == null) return null;
        for (int index = 0; index < 10; index++) if (ipv6[index] != 0) return ipv6;
        return ipv6[10] == (byte) 0xff && ipv6[11] == (byte) 0xff ? null : ipv6;
    }

    /** Four decimal octets; no leading zeros, at most three digits each. */
    private static byte[] ipv4(String text) {
        String[] parts = text.split("\\.", -1);
        if (parts.length != 4) return null;
        byte[] bytes = new byte[4];
        for (int index = 0; index < 4; index++) {
            String part = parts[index];
            if (!part.matches("0|[1-9][0-9]{0,2}") || Integer.parseInt(part) > 255) return null;
            bytes[index] = (byte) Integer.parseInt(part);
        }
        return bytes;
    }

    /**
     * Eight groups of one to four hex digits; {@code ::} stands for one or more zero groups, and
     * an IPv4 address may take the last two groups.
     */
    private static byte[] ipv6(String text) {
        int gap = text.indexOf("::");
        if (gap >= 0 && text.indexOf("::", gap + 1) >= 0) return null;
        // Rust takes an IPv4 address only as the last groups, never before the gap.
        if (gap >= 0 && text.substring(0, gap).indexOf('.') >= 0) return null;
        int[] head = gap < 0 ? groups(text, 8) : groups(text.substring(0, gap), 7);
        if (head == null) return null;
        int[] tail = gap < 0 ? new int[0] : groups(text.substring(gap + 2), 7 - head.length);
        if (tail == null || (gap < 0 && head.length != 8)) return null;
        byte[] bytes = new byte[16];
        for (int index = 0; index < head.length; index++) put(bytes, index, head[index]);
        for (int index = 0; index < tail.length; index++) put(bytes, 8 - tail.length + index, tail[index]);
        return bytes;
    }

    private static void put(byte[] bytes, int group, int value) {
        bytes[2 * group] = (byte) (value >> 8);
        bytes[2 * group + 1] = (byte) value;
    }

    /** Colon-separated groups, at most {@code limit}; an IPv4 address may end them. */
    private static int[] groups(String text, int limit) {
        if (text.isEmpty()) return new int[0];
        String[] parts = text.split(":", -1);
        int last = parts.length - 1;
        byte[] ipv4 = parts[last].indexOf('.') >= 0 ? ipv4(parts[last]) : null;
        if (parts[last].indexOf('.') >= 0 && ipv4 == null) return null;
        int count = ipv4 == null ? parts.length : parts.length + 1;
        if (count > limit) return null;
        int[] groups = new int[count];
        for (int index = 0; index < (ipv4 == null ? parts.length : last); index++) {
            if (!parts[index].matches("[0-9A-Fa-f]{1,4}")) return null;
            groups[index] = Integer.parseInt(parts[index], 16);
        }
        if (ipv4 != null) {
            groups[last] = (ipv4[0] & 0xff) << 8 | (ipv4[1] & 0xff);
            groups[last + 1] = (ipv4[2] & 0xff) << 8 | (ipv4[3] & 0xff);
        }
        return groups;
    }

    /** How Rust prints an address in a URL: IPv6 in brackets, the longest zero run as {@code ::}. */
    static String host(InetAddress address) {
        byte[] bytes = address.getAddress();
        if (bytes.length == 4) return address.getHostAddress();
        int[] groups = new int[8];
        for (int index = 0; index < 8; index++) groups[index] = (bytes[2 * index] & 0xff) << 8 | (bytes[2 * index + 1] & 0xff);
        int start = -1;
        int length = 1;
        for (int index = 0; index < 8; index++) {
            int end = index;
            while (end < 8 && groups[end] == 0) end++;
            if (end - index > length) {
                start = index;
                length = end - index;
            }
        }
        StringBuilder text = new StringBuilder("[");
        for (int index = 0; index < 8; index++) {
            if (index == start) {
                text.append("::");
                index += length - 1;
                continue;
            }
            if (index > 0 && index != start + length) text.append(':');
            text.append(Integer.toHexString(groups[index]));
        }
        return text.append(']').toString();
    }
}
