# 20. コマンドラインとスクリプト

[目次](README.md) ・ 前の章: [19. キーボードショートカット](19-shortcuts.md#19-キーボードショートカット) ・ 次の章: [21. AI エージェントから使う（MCP）](21-mcp.md#21-ai-エージェントから使うmcp)

> **この章でできること**
>
> - コマンドラインでプロジェクトを作り、ビルドする
> - ビルドしたディスクの構造を検査する

GUI と同じ操作は `disccraft-cli` からでもできる（ビルド、プロジェクトの検査、スクリプトの実行）。Windows では
`disccraft.exe` と同じフォルダー（インストールしたなら `C:\Program Files\DiscCraft`）にある。macOS では別のダウンロード
（`disccraft-cli-…-macos-universal.zip`）、Linux のパッケージではコマンドとして入り、AppImage は最初の引数に `disccraft-cli` を
付けると動く。

```
disccraft-cli commands [--json]
disccraft-cli exec <project.dcproj> <command> [params-json] [--replace]
disccraft-cli run <project.dcproj> <script.jsonl> [--replace]
disccraft-cli inspect <project.dcproj> [--json]
disccraft-cli build <project.dcproj> --out <dir>
disccraft-cli build <project.dcproj> --iso <file> [--cache <dir>] [--audio-language ja] [--fit]
disccraft-cli build <project.dcproj> --ddp <dir>
disccraft-cli build-from <ディスクのフォルダー | .iso> --iso <file> | --out <dir> | --ddp <dir> [--name <名前>]
disccraft-cli bd-chapters <D: | ディスクのフォルダー | .mpls> [--playlist 1 | --all] [--json | --ogm]
disccraft-cli check-disc <ディスクのフォルダー | .iso | DDP のフォルダー> [--streams] [--json] [--format dvd | bd]
disccraft-cli disc-info [--recorder E:]
disccraft-cli --version
```

- `commands` はエンジンのコマンドの一覧（ID、表示名、メニューの場所、ショートカット、パラメーター）。`--json` で JSON。
  同じ一覧は [25. コマンドの一覧](25-commands.md#25-コマンドの一覧) にもある
- `exec` はコマンド 1 つを実行して結果を JSON で出す。変更はプロジェクトのファイルに保存する: コマンドラインで指定した
  もの、`file.saveAs` のあとは新しいほう
- `run` は JSON Lines のスクリプトを実行する。1 行が 1 コマンドで `{"command": "...", "params": {...}}`。
  `#` と `//` で始まる行は無視。スクリプトは 16 MB まで。最後に残った変更は、そのときスクリプトがいるプロジェクトのファイルに保存する:
  `file.open` か `file.saveAs` のあとはそのファイルで、コマンドラインで指定したものではない。スクリプトの中の `file.open` と
  `file.new` は保存していない変更を捨てるので、その前に `file.save` を置く。失敗した行があると、その行を言うエラー
  （`error: line 5: missing parameter "name"`、終了コード 1）でスクリプトは止まり、それより前の行の変更は保存しない
  （その前の `file.save` やビルドが書いたものは残る）
- `exec` か `run` が開いたあとに、ほかのプログラム（ほかの `run`、窓）がプロジェクトのファイルを保存していたら、何も書かず、
  そのことと次にすることを言うエラーで終わる（`‹パス›: another program saved the project's file after DiscCraft opened it
  here (‹n› bytes then, ‹n› now), so the changes were not written: run again …`）。今のファイルに対してもう一度実行するか、
  `--replace` を付けて、ほかのプログラムの変更の上に保存する。スクリプトの中の、そのプロジェクトのファイルへの `file.save` と
  `file.saveAs` も同じように断り、`"replace": true` で上に保存する（[25.1](25-commands.md#251-プロジェクト-file)）。時刻だけが
  動いたファイルには、エラーにせず保存する
- `inspect` はプロジェクトの要約（`--json` で `project.inspect` の JSON）
- `build` は `--out` でフォルダー、`--iso` でイメージ、`--ddp` で DVD の DDP イメージ（そのフォルダーに）を作る。
  `--cache` で変換した素材の置き場所を、
  `--audio-language` で言語の付いていない音声の言語（ISO 639-1）を指定する。書き込み先のドライブの空きが、ディスクと変換の分より
  少ないときは、始める前に標準エラー出力の警告で知らせる（`warning: the build needs about 23000 MiB, …`）。必要な大きさは
  見積もりなので、ビルドは続ける。1 秒のコマ数が、変換する Blu-ray の形式で映せる数より多いビデオも、合う形式と一緒に同じように知らせる
  （[12. プロジェクトをチェックする](12-check.md#12-プロジェクトをチェックする)）。なくなった項目へのリンクなど、ディスクを
  作れるエラーも同じように警告で知らせ、ウィンドウの **無視して続行** と同じく、そのまま作る。`--out` のフォルダーに前に作った
  ほかの種類のディスク（Blu-ray をビルドするときの DVD の `VIDEO_TS` と `AUDIO_TS`、DVD をビルドするときの Blu-ray の `BDMV` と
  `CERTIFICATE`）があるときも同じように知らせる（`warning: ‹フォルダー› holds a DVD made before (VIDEO_TS) beside the Blu-ray
  built there: …`）。ビルドはそれをそのまま残す（[14.6](14-build.md#146-出力について)）。`--iso` のファイルにほかの種類のディスクの
  イメージがあるときは置き換えず、ウィンドウと同じく、ビルドは初めにエラーで止まる（`… the image there is a DVD's, which a Blu-ray Disc
  build does not replace …`。[14.2](14-build.md#142-保存先)）。同じ種類のものは置き換える。できたディスクがプロジェクトの容量より
  大きいときは、ビルドのあとの警告が 2 つの大きさと一緒に知らせる（`warning: the disc was made, but takes 4800000000 bytes, more
  than the 4700000000 bytes of the disc chosen: …`）。ディスクは残り、ビルドは成功で終わる（終了コード 0）。DiscCraft が
  ビットレートを決めたビデオがあれば、どこまで下げれば入るかをノートが言う（`note: building again with --fit lowers the bit
  rate DiscCraft chose for the video from 6740 to 6340 kbit/s, so that the disc fits`）。`--fit` を付けると、画面の
  **収まるようにビルドし直す** と同じく、そのビットレートでビルドし直す（2 回まで。[14.6](14-build.md#146-出力について)）。
  2 層の DVD より大きい DVD のイメージと DDP イメージは作らず、ビルドはその大きさを言うエラーで終わる（終了コード 1）が、
  あとに同じノートが続き、`--fit` はこれもビルドし直す。
  プロジェクトに下げたビットレートを使っているあいだは、ビルドのたびにそう言い（`note: the bit rate DiscCraft chose for the
  video is lowered to take 1 MiB off the disc, as a build came out larger than the disc (built again once); …`）、
  `exec <project.dcproj> disc.forgetFit` で戻す
- `build-from` は、プロジェクトなしで、前に作ったディスクから作る（ビルドパネルの **ソース** と同じ。[14.6](14-build.md#146-出力について)）: ディスクのフォルダー（`VIDEO_TS` か `BDMV` のあるフォルダー、そのフォルダー、ドライブ）から `--iso` でイメージ、`--ddp` で DVD の DDP イメージ。イメージ（`.iso`）から `--out` でディスクのフォルダー、`--ddp` で DVD の DDP イメージ。DVD か Blu-ray かはソースのとおり。`--name` でフォルダーから作るイメージのボリューム名（なければイメージのファイル名から）。イメージから作るフォルダーの場所に、前に作ったほかの種類のディスクがあるときは、それをそのまま残し、`build` と同じ警告をビルドのあとに出す
- `bd-chapters` は Blu-ray のプレイリストの一覧（長さ、チャプターの数、クリップ）と、いちばん長いメインのプレイリストのチャプター（始まりの時刻と長さ）を出す。

  > **詳しく**
  >
  > - ドライブのディスク（`D:`）、ディスクのフォルダー、その `BDMV` か `PLAYLIST` のフォルダー、`.mpls` ファイル 1 つのどれでもよい
  > - `--playlist 2` でほかのプレイリスト、`--all` ですべてのプレイリストのチャプター、`--json` で全部を秒の JSON、`--ogm` で OGM のチャプターファイル（`CHAPTER01=00:00:00.000`）の形
  > - 同じ映像の Blu-ray と同じ位置にチャプターポイントを置くときに使える
  > - 読むのはプレイリストだけ（暗号化されたディスクもプレイリストは暗号化されていないが、その映像は使えない）
- `check-disc` は、ビルドした DVD-Video か Blu-ray（HDMV）のディスクの構造を、再生や書き込みの前に検査する。プロジェクトなしで
  できたディスクをそのまま読み、見つけた壊れた参照や範囲を、ファイルとその中の対象と一緒にすべて出す。エラーがあれば
  終了コード 1 で終わる（スクリプトがそこで止められる）。何も書かない。

  > **詳しく**
  >
  > - ビルドした出力先のフォルダー、その `VIDEO_TS` か `BDMV` のフォルダー、イメージ（`.iso`）、DDP イメージのフォルダーの
  >   どれでもよい。イメージはその中を直接読み、ファイルはフォルダーと同じ名前で出す（`VIDEO_TS/VTS_01_0.IFO`、
  >   `BDMV/PLAYLIST/00001.mpls`）
  > - DVD-Video: 各 IFO とその BUP（あるか、同じか、自分の大きさの欄とファイル、中のすべての表）、`VIDEO_TS.IFO` が挙げる
  >   タイトルセット、各タイトルのタイトルセット・タイトル番号・チャプターの数、各 PGC のプログラムとセル（各セルが VOB の
  >   ファイルの中にあり、VOBU の頭で、その VOB とセルの NAV パックがあるか）、VOBU とタイムのマップ、コマンドとメニューの
  >   ボタンのジャンプとリンク（タイトル、メニュー、PGC、プログラム、行、ボタン）、イメージなら各タイトルセットと VOB の位置
  > - Blu-ray: `index.bdmv`、`MovieObject.bdmv`、各プレイリストとクリップ情報のファイル（あるか、中のすべてのブロックがファイルに
  >   収まるか、`BACKUP` の写しと同じか）、ファーストプレイとトップメニューからムービーオブジェクトへ（どちらもなしの
  >   0xFFFF でもよい。Encore はファーストプレイが止まるディスク、タイトルボタンを決めないディスクにそう書く）、
  >   各タイトルからムービーオブジェクトへ、コマンドの
  >   ムービーオブジェクト・タイトル・プレイリスト・マーク、各プレイアイテムのクリップ情報とストリームのファイルと、IN と OUT が
  >   クリップの中にあるか、各チャプターマークがそのプレイアイテムの中にあるか、ストリームのファイルがクリップの言う長さあるか、
  >   メニューのボタン（既定のボタン、隣、絵、コマンド）、途中のマークからくり返すメニューのボタンが、そのマークから読み始める
  >   プレーヤーにも届くか
  > - `--streams` を付けると、Blu-ray のストリームのファイルの映像も全部最後まで読み（ディスクをコピーするのと同じくらい時間が
  >   かかる）、H.264 と MPEG-2 がプレーヤーのデコーダーの要るものを守っているかを検査する: 各ピクチャのパラメーターセットと
  >   メッセージとアクセスユニットデリミターとスライス、再生を始められるところ（パラメーターセットが変わるのは、IDR ピクチャで
  >   始め直すところだけ）、プロファイルとレベルの上限、デコーダーが持っておくピクチャの数（表示を待つピクチャがあるところで
  >   タイトルの部分が始まっても、その数とフレームの大きさが変わらないこと）、ストリームが要ると言うバッファー（ストリームの
  >   初めから終わりまで言うか、どこでも言わないか。パラメーターセットが別のバッファーを言う所からは、H.264 の C.1.1 の
  >   とおりそのバッファーで数え、そこを注意で言う）、時刻（IDR ピクチャの前までのピクチャは、どれもそこからのピクチャより先に
  >   表示され、ピクチャの間は固定のフレームレートの言うとおり）、届いたパケットが通るバッファー。ストリームの
  >   ファイルごとに、映像が何で、どのくらいの速さで届き、バッファーがどこまで埋まるかも出す。DVD では、どの VOB の映像も
  >   最後まで読み、各シーケンスヘッダーを、その VOBS のビデオの属性（`VIDEO_TS.VOB` はディスクのメニューの、`VTS_xx_0.VOB` は
  >   タイトルセットのメニューの、`VTS_xx_1.VOB` からはそのタイトルの）と比べる: ピクチャの大きさ、縦横比、フレームレート、
  >   MPEG-1 か MPEG-2 か。DVD のどの大きさでもないものと、ほかの縦横比、フレームレート、符号化はエラー、DVD のほかの大きさ
  >   （属性が 720 と言うところの 352 や 704）は警告で、前のシーケンスヘッダーから変わるところも警告。VOBS ごとに、属性の
  >   言うこと、ピクチャとシーケンスヘッダーの数、シーケンスヘッダーの種類ごとのピクチャの数を出す
  > - DVD（`VIDEO_TS`）と Blu-ray（`BDMV`）の両方があるフォルダー（DVD のあった場所に Blu-ray をビルドすると、そうなる）は、
  >   DVD-Video として、`--format bd` なら Blu-ray として検査する（ディスクが 1 つのフォルダーとイメージでは `--format` は何も
  >   変えない）。警告 `two-discs` が、両方あることと、どちらを検査したかを言う（`Format:` の行、`--json` の `format` も）
  > - 問題はエラーか警告で、種類（`missing-file`、`truncated`、`parse`、`backup`、`reference`、`range`、`size`、`layout`、
  >   `not-a-disc`、`two-discs`、`unreadable`（読めないイメージ）。
  >   `--streams` では `headers`、`level`、`buffer`、`timing`、`transport` も）と合わなかった数を付けて出す。たとえば
  >   `error   [range] BDMV/PLAYLIST/00000.mpls, mark 2: at 135000 (45 kHz), outside play item 1's IN 0 to OUT 90000`。
  >   `--json` で同じものを JSON に（`checked`、`file` と `facts` を持つ `streams`、`severity`・`kind`・`file`・`object`・`message`
  >   を持つ `problems`）
  > - プロジェクトのファイル（`.dcproj`）を指定すると、そうと言う（`not-a-disc`）: ビルドしてから、ビルドしたフォルダーかイメージを検査する
  > - 通ったディスクは、上に挙げた構造が正しい。プレーヤーで再生できるかは別の確かめ（[13. プレビューする](13-preview.md#13-プレビューする)
  >   とプレーヤー）で、書き込んだディスクがイメージと同じに読めるかも別（[14. ビルドする](14-build.md#14-ビルドする) の `verify`）
  > - ほかのツールで作った DVD も、フォーマットの範囲で読む（表の並び、タイトルセットのメニューとその `VTS_xx_0.VOB`、
  >   セルや副映像ストリームの欄の値、ほかのオーディオとビデオの属性、`VIDEO_TS.VOB` のないコマンドだけの VMGM、セルのコマンド、
  >   メニューのハイライトのボタングループのどの組み方など、DiscCraft の書かない形も）。
  >   DiscCraft の扱わない構造（複数のアングルのセルなど）は `parse` のエラーとして出す。
  >   タイトルセットへのジャンプ（そのメニューとタイトル）と VMGM のタイトルメニューへのジャンプも行き先があるかを、セルが指す
  >   セルのコマンドもあるかを見る。こうしたディスクは、プレビュー（`preview.open` の `path`）でもタイトルセットのメニューから
  >   動き、タイトルを終えたとき（`finish`）とメニューの時間切れに、セルのコマンドが走る
- `disc-info` は、レコーダーに入っているディスクについてドライブが答えることを出す: DVD+R と DVD+RW のメディア ID、空か、
  追記できるか、閉じているか、セッションの数、トラックごとの始まりと大きさ、予約されているか、空か、次に書く位置、最後に
  書いたセクター、2 層のディスクなら 1 層目（空の DVD+R DL に前に止まった書き込みがあるかも）、書き換え型のディスクならドライブがフォーマットできる大きさ。何も書かない。書き込みに失敗したディスクに何が残ったかを調べるときに使う（Windows。`recorders` と
  `burn` は [ビルドする](14-build.md#14-ビルドする) にある）
- `recorders`、`burn`、`verify`、`disc-info` は、今は Windows だけ。macOS と Linux では、
  `` writing discs is not available on this system yet: build a folder (`build --out`) or a disc image (`build --iso`), and write it to a disc with other software ``
  と言う（`recorders` は終了コード 0、ほかは 1）。`build --out` か `build --iso` でビルドし、ディスクを書き込むほかのソフトで書く
- `exec`、`run`、`build`、`disc-label`、`mcp`（`--bridge` なし）は、メディアファイルについて知ったこと（長さ、索引、取り出した
  音。音のある静止画のメニューのビデオの大きさ）を窓と同じメディアキャッシュに覚え、次の実行でも窓でも読み直さない:
  環境設定 ▸ メディアで選んだフォルダー
  （[18.5](18-preferences.md#185-メディア)）、選んでいなければ設定の隣のフォルダーで、大きさの上限と **クリーンアップ** も同じ。
  設定は読むだけで書き換えない。窓とコマンドラインが同時に使ってもよい。`--no-media-cache`（または環境変数
  `DISCCRAFT_NO_MEDIA_CACHE=1`）なら何も覚えず、ファイルをそのつど読む。どちらでもディスクはバイトまで同じ。フォルダーを
  作れない・書けないときは、前と同じくキャッシュなしで続ける。`inspect`、`check-disc`、`disc-info` とほかのコマンドは使わず、
  `build` の `--cache` は別のフォルダー（変換したもの）
- `--version` は、どの版の DiscCraft かを、ウィンドウの **ヘルプ ▸ DiscCraft について** と同じに言う: リリースの版
  （`disccraft-cli 0.1.0-alpha.29` など）か、ソースから作ったものなら `0.1.0 (development build)`。問題の報告に書く
  （[23.4](23-troubleshooting.md#234-報告と新しい版)）。
