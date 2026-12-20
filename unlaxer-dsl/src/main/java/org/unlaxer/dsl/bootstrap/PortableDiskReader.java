package org.unlaxer.dsl.bootstrap;

import java.io.IOException;
import java.nio.channels.Channels;
import java.nio.channels.FileChannel;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.regex.Pattern;

/**
 * The reader of every system without the native library, such as Windows, macOS and older Linux C
 * libraries. The JDK has no nonblocking open, so a file that another process replaces with a FIFO
 * between the checks and the open can still block; everything else is checked as usual (#1116).
 */
final class PortableDiskReader {
    private PortableDiskReader() {}

    private static final Pattern DEVICE_ROOT = Pattern.compile("[\\\\/]{2}[.?][\\\\/].*", Pattern.DOTALL);
    private static final Pattern DEVICE_NAME = Pattern.compile(
        "(?:CON|PRN|AUX|NUL|CONIN\\$|CONOUT\\$|(?:COM|LPT)[0-9\u00b9\u00b2\u00b3]) *(?:[.:].*)?",
        Pattern.CASE_INSENSITIVE | Pattern.DOTALL);

    static UBNFPackageResolver.OpenedSource openSource(Path path) throws IOException {
        var channel = FileChannel.open(path, StandardOpenOption.READ);
        try {
            boolean seekable;
            try { channel.position(); seekable = true; }
            catch (IOException exception) { seekable = false; }
            return new UBNFPackageResolver.OpenedSource(Channels.newInputStream(channel),
                seekable, seekable ? channel.size() : 0);
        } catch (IOException | RuntimeException | Error failure) {
            channel.close();
            throw failure;
        }
    }

    /** Whether even a stat of {@code path} may reach a device or named pipe instead of a file. */
    static boolean device(Path path) {
        return path.getFileSystem() == java.nio.file.FileSystems.getDefault()
            && java.io.File.separatorChar == '\\' && windowsDevice(path.toString());
    }

    /** The rule of {@link #device} on plain text, the same as Rust {@code windows_path::device}. */
    static boolean windowsDevice(String path) {
        String name = path.substring(Math.max(path.lastIndexOf('\\'), path.lastIndexOf('/')) + 1);
        return DEVICE_ROOT.matcher(path).matches() || DEVICE_NAME.matcher(name).matches();
    }
}
