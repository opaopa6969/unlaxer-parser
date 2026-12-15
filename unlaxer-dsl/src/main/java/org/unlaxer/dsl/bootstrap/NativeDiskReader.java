package org.unlaxer.dsl.bootstrap;

import java.io.FileDescriptor;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.ByteArrayOutputStream;
import java.nio.file.Files;
import java.nio.file.FileSystemException;
import java.nio.file.FileAlreadyExistsException;
import java.nio.file.NoSuchFileException;
import java.nio.file.AccessDeniedException;
import java.nio.file.Path;
import java.util.Locale;

/** POSIX の nonblocking open と同じ handle の fstat を提供する小さな JNI 境界。 */
final class NativeDiskReader {
    private NativeDiskReader() {}

    /** The library of one OS and CPU; no resource means that the disk is never touched there. */
    private static final class Resource {
        static final String PLATFORM = platform(), SUFFIX = PLATFORM.startsWith("darwin") ? ".dylib" : ".so";
        static final java.net.URL LOCATION = NativeDiskReader.class.getResource(
            "native/" + PLATFORM + "/libunlaxer_disk_reader" + SUFFIX);

        private static String platform() {
            String os = System.getProperty("os.name").toLowerCase(Locale.ROOT);
            String arch = System.getProperty("os.arch");
            if (arch.equals("x86_64")) arch = "amd64";
            if (arch.equals("arm64")) arch = "aarch64";
            return (os.contains("linux") ? "linux" : os.contains("mac") ? "darwin" : "unsupported") + "-" + arch;
        }
    }

    /**
     * Fails where no library exists, before a caller stats the path: on Windows a stat alone
     * would contact the host of a UNC path or connect to a named pipe (#1116).
     */
    static void requireAvailable() throws IOException {
        if (Resource.LOCATION == null)
            throw new IOException("native disk reader is unavailable for " + Resource.PLATFORM);
    }

    private static final class Library {
        static final IOException FAILURE = load();
        private static IOException load() {
            try { requireAvailable(); } catch (IOException unavailable) { return unavailable; }
            var location = Resource.LOCATION;
            try {
                if (location.getProtocol().equals("file")) {
                    // 展開済みの classpath（target/classes など）は、その場所から読み込む。
                    // 一時ファイルへ書かないので、RLIMIT_FSIZE で書込みを制限した process でも
                    // disk access の前に失敗しない。jar の中の resource だけを下で展開する。
                    System.load(Path.of(location.toURI()).toAbsolutePath().toString());
                    return null;
                }
                try (var input = location.openStream()) {
                    Path library = Files.createTempFile("unlaxer-disk-reader-", Resource.SUFFIX);
                    try {
                        // createTempFile の所有者専用 permission を置換copyで失わない。
                        try (var output = Files.newOutputStream(library)) { input.transferTo(output); }
                        System.load(library.toAbsolutePath().toString());
                    } finally {
                        Files.deleteIfExists(library);
                    }
                }
                return null;
            } catch (IOException | UnsatisfiedLinkError | SecurityException | java.net.URISyntaxException
                     | IllegalArgumentException | java.nio.file.FileSystemNotFoundException failure) {
                return new IOException("cannot load native disk reader", failure);
            }
        }
    }

    @FunctionalInterface interface AfterOpen { void run() throws IOException; }
    @FunctionalInterface interface StreamFactory { FileInputStream open(FileDescriptor descriptor); }

    static UBNFPackageResolver.OpenedSource openSource(Path path) throws IOException {
        return openSource(path, () -> {});
    }

    static UBNFPackageResolver.OpenedSource openSource(Path path, AfterOpen afterOpen) throws IOException {
        return openSource(path, afterOpen, FileInputStream::new);
    }

    static UBNFPackageResolver.OpenedSource openSource(Path path, AfterOpen afterOpen, StreamFactory factory) throws IOException {
        if (path.getFileSystem() != java.nio.file.FileSystems.getDefault())
            throw new IOException("native disk reader requires the default filesystem");
        if (Library.FAILURE != null) throw new IOException(Library.FAILURE.getMessage(), Library.FAILURE);
        // UnixPath.toUri は filesystem の生バイトを percent escape として保持する。
        // toString の再encodeでは不正UTF-8のファイル名が置換されてしまう。
        String raw = path.toAbsolutePath().toUri().getRawPath();
        var encoded = new ByteArrayOutputStream(raw.length());
        for (int i = 0; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if (c == '%') {
                encoded.write(Integer.parseInt(raw.substring(i + 1, i + 3), 16));
                i += 2;
            } else {
                encoded.write(c);
            }
        }
        byte[] bytes = encoded.toByteArray();
        FileDescriptor descriptor;
        try { descriptor = open(bytes); }
        catch (OpenFailure failure) {
            // 従来の NIO 例外分類と path を保ち、呼出側の診断を変えない。
            if (failure.kind == 1) throw new NoSuchFileException(path.toString());
            if (failure.kind == 2) throw new AccessDeniedException(path.toString());
            if (failure.kind == 3) throw new FileSystemException(path.toString(), null,
                failure.getMessage() + " or unable to access attributes of symbolic link");
            if (failure.kind == 4) throw new FileAlreadyExistsException(path.toString());
            throw new FileSystemException(path.toString(), null, failure.getMessage());
        }
        FileInputStream stream;
        try { stream = factory.open(descriptor); }
        catch (RuntimeException | Error failure) {
            // FileInputStream に所有権が渡る前の SecurityException/OOM でも fd を残さない。
            closeUnowned(descriptor);
            throw failure;
        }
        try {
            afterOpen.run();
            long size = regularSize(descriptor);
            return new UBNFPackageResolver.OpenedSource(stream, size >= 0, Math.max(size, 0));
        } catch (IOException | RuntimeException | Error failure) {
            stream.close();
            throw failure;
        }
    }

    private static final class OpenFailure extends IOException {
        private static final long serialVersionUID = 1L;
        final int kind;
        OpenFailure(int kind, String message) { super(message); this.kind = kind; }
    }

    private static native FileDescriptor open(byte[] path) throws IOException;
    private static native void closeUnowned(FileDescriptor descriptor);
    private static native long regularSize(FileDescriptor descriptor) throws IOException;
}
