# disk reader の native 境界（#911）

Java の disk reader は POSIX `open(O_RDONLY | O_NONBLOCK | O_CLOEXEC)` と
同じ fd の `fstat` を小さな JNI 境界で呼ぶ。Rust の既存 reader と同じ順に、
path の型・サイズ、open、handle の型・サイズ、上限＋1バイトの順で検査する。
通常 parser、SourceReader 注入、未保存 buffer はこの native 境界を使わない。

JNI が返した正確な FileDescriptor を FileInputStream が所有する。検査に失敗した
場合も try-with-resources で閉じる。別 worker や timeout 後に放棄する thread は作らない。
open が成功しない socket は既存の対象別診断へ正規化する。path の再statは、
開けなかった対象の診断のためだけに使い、開いた handle の型検査には使わない。

filesystem のファイル名は Path.toUri の percent escape から生バイトへ戻す。
Path.toString を UTF-8 へ再encodeすると、非UTF-8の名前が別の名前へ置換されるため使用しない。
本文は既存の strict UTF-8 decoder を維持する。

## ビルドと配布の境界

第三者の runtime library は追加しない。JNI の実装はこの repository の C ソースで、
ビルド時に JDK headers と C compiler (`CC`、既定 `cc`) を使う。
既存の Maven antrun 3.1.0 を再利用し、Java21・Java17 の各 module の process-resources で
`build-disk-reader.sh` を実行する。公開済み3.3.0の配布物は変更しない。

native library は jar 内の OS・CPU 別 resource に入り、初回 disk access 時に
専用の一時ファイルへ展開し System.load した後、ファイルを削除する。
展開済みの classpath（`target/classes` など、resource が `file:` の URL）では展開せず、
その場所から System.load する。このため書込みを `RLIMIT_FSIZE` で制限した process でも
読み込みは失敗しない（CLI の `fileSizeLimit` の場合）。jar から起動して書込みが 0 byte に
制限されている場合は、下の標準の読み方に切り替わる。
実行時の compiler、Python、外部 helper process は不要。

検証・配布対象は Linux x86_64、JDK17/21 とビルド環境と互換な libc。
Linux/macOS・x86_64/ARM64 の build 分岐はあるが、Linux x86_64 以外は未検証。
Maven Central の jar が含む library は Linux x86_64（glibc 2.33 以降）だけである。
通常parserとSourceReader/FileSystemPortへの注入はnative libraryを必要としない。
公開済み3.3.0を再配布・上書きしない。

## library を使えない環境（#1116）

Windows・macOS・ほかの CPU・古い glibc や musl・一時ディレクトリへ書けない環境と、既定でない filesystem（zip の中など）では、
JDK の `FileChannel` で読む（`PortableDiskReader`）。型・サイズ・上限＋1バイト・strict UTF-8 の検査と診断は同じ。
違いは 1 つだけで、検査のあと open の前に、ほかの process がファイルを writer のない FIFO へ差し替えると、open が止まりうる。
JDK の標準 API に、待たない open がないためである。信頼できない process と directory を共有する用途では、Linux x86_64 で使う。

Windows では、path を調べるだけで別の host や named pipe につながることがある。そこで、disk に触る前に次を断る。両版とも同じ。

- 文書と違う drive・share の import（`'other' has different root` など）。
- device の名前（`NUL`・`COM1`・`con.ubnf` など）と、`\\.\`・`\\?\` で始まる path。「通常ファイルでない」と答える。
  規則は文字列だけの関数で、共通表 `spec-corpus/windows-device-paths.tsv` を Java と Rust の単体試験が使う。

symbolic link の先が別の host を指すときは、OS が link をたどる。`PortableDiskReaderTest` は、library のない JVM で
import を読めること、zip の中、検査と診断、writer のある FIFO への差替えを確かめる。

## 検証

`spec-corpus/disk-reader-replacements.tsv` が共通入力と独立期待値。
local import・manifest・lock について、通常ファイル、writerなし/ありFIFO、socket、
`/dev/zero`、`/dev/null`、directory、過大通常ファイルを使う。
stat後/open前とopen後/fstat前の差替えを callback で決定的に行う。
socketはopen自体が失敗するので後者の対象外。各版45観測を検査する。

Javaの NativeDiskReaderTest は writerなしFIFOの繰返し拒否、後続正常読取り、
descriptor数が増えないことも検査する。O_NONBLOCKを外したmutationはdeadline後に
writerを接続してworkerを回収してから失敗させる。

実stdio/CLIの決定的差替え21件は `DiskReaderProtocolConformanceTest` が駆動する。
元の local import 17件、package document 27件、artifact 39件の fixture は変更しない。
CI の cross-language-cli・jdk17-parity で NativeDiskReaderTest の全7メソッド、
ubnf-authoring で実stdio/CLI比較を必須とし、opt-in契約で skip 0 を検査する。
Rust は `cargo test -p unlaxer-generator --lib reader_` で共通fixtureと既存reader試験を実行する。

open の OS エラーは `spec-corpus/disk-reader-open-errors.tsv` の6条件で検証する。
同じエラーを実 NIO と JNI に返し、例外型と message を独立期待値に照合する。
Rust の local reader も同じ errno と期待 message を使う。EPERM の理由、EACCES/ENOENT/EEXIST の
path 表示、ELOOP の補足文を保ち、package の対象別診断へ渡す前に情報を失わない。
