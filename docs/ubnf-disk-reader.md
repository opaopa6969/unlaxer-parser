# disk reader の native 境界（#911、実装中）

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
実行時の compiler、Python、外部 helper process は不要。

現実装は POSIX の Linux/macOS、x86_64/ARM64 をビルド対象とする。
ローカルで検証した対象は Linux x86_64。macOS/ARM64 の検証・配布証跡はまだない。
各 jar にはビルド host 用の library だけが入るため、別 OS・CPU へそのまま配布できない。
全 target の bundle または platform 別配布の契約は、merge 前に確定する必要がある。
resource がない環境では停止し得る旧 reader へ fallback せず、disk access を失敗させる。
これは未確認の platform の受理集合を維持したという主張ではない。

## 検証

`spec-corpus/disk-reader-replacements.tsv` が共通入力と独立期待値。
local import・manifest・lock について、通常ファイル、writerなし/ありFIFO、socket、
`/dev/zero`、`/dev/null`、directory、過大通常ファイルを使う。
stat後/open前とopen後/fstat前の差替えを callback で決定的に行う。
socketはopen自体が失敗するので後者の対象外。各版45観測を検査する。

Javaの NativeDiskReaderTest は writerなしFIFOの繰返し拒否、後続正常読取り、
descriptor数が増えないことも検査する。O_NONBLOCKを外したmutationはdeadline後に
writerを接続してworkerを回収してから失敗させる。

実stdio/CLIの決定的差替え21件、Java17/21の18単体テスト（mutation含む）は成功。
未完了: 既存corpusの回帰検証、追加ファイル名/キャンセル試験、CI skip 0契約、配布範囲の確定、
台帳と既存packages文書の更新。これらが揃うまで #911 を完了扱いにしない。
