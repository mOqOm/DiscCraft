[English](README.md) | 日本語

<p align="center">
  <img src="assets/app-icon/hicolor/128x128/apps/io.github.mOqOm.DiscCraft.png" width="128" height="128" alt="DiscCraft のアイコン: 青いタイルに版画のビーバー">
</p>

<h1 align="center">DiscCraft</h1>

<p align="center">
  <b>Adobe Encore と同じ使い方の、Pure Rust で書いた DVD / Blu-ray Disc のオーサリングソフト。</b><br>
  メニュー、チャプター、音声と字幕のトラック、ポップアップメニュー、ナビゲーションを、<br>
  ディスクに要る形に変換して、フォルダー、ISO イメージ、ディスクに書き出す。<br>
  オープンソースで、自分のコンピューターだけで動く。
</p>

<p align="center">
  <img alt="Pure Rust" src="https://img.shields.io/badge/pure-Rust-b7410e?style=flat-square&logo=rust">
  <img alt="Windows x64: 確認済み" src="https://img.shields.io/badge/Windows%20x64-tested-2f7bf5?style=flat-square">
  <img alt="macOS と Linux: ビルドのみ、未確認" src="https://img.shields.io/badge/macOS%20%C2%B7%20Linux-built%2C%20not%20tested-6b7280?style=flat-square">
  <img alt="ライセンス: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20%2F%20Apache--2.0-3a3a3a?style=flat-square">
  <img alt="状態: アルファ版" src="https://img.shields.io/badge/status-alpha-d69e2e?style=flat-square">
</p>

<p align="center">
  <a href="https://github.com/mOqOm/DiscCraft/releases/latest"><b>ダウンロード</b></a> ·
  <a href="docs/manual/ja/README.md">ユーザーマニュアル</a> ·
  <a href="CHANGELOG.ja.md">変更の記録</a> ·
  <a href="https://github.com/mOqOm/DiscCraft/issues">Issues</a>
</p>

<br>

<p align="center">
  <img src="docs/images/hero-ja.png" alt="Blu-ray Disc のプロジェクトを開いた DiscCraft: メニュービューアーに、朝焼けの上に題名と 3 つのボタンのあるメインメニュー。左にプロジェクトの素材、下に映画のタイムライン（4 つのチャプター、オーディオトラック、日本語と英語の字幕トラック）" width="100%">
  <br>
  <sub>Blu-ray Disc のプロジェクト: メニュービューアーのメインメニューと、チャプター、音声、2 つの字幕トラックのある映画のタイムライン。<br>このページの絵はどれも DiscCraft
  の画面そのもので、このページのために作ったサンプルのプロジェクトを開いたもの。</sub>
</p>

<p align="center">
  <a href="#特長">特長</a> ·
  <a href="#できることの一覧">できることの一覧</a> ·
  <a href="#規格どおりのディスク">ディスク</a> ·
  <a href="#エージェントのために">エージェント</a> ·
  <a href="#中のしくみ">中のしくみ</a> ·
  <a href="#使い始める">使い始める</a> ·
  <a href="#ダウンロード">ダウンロード</a> ·
  <a href="#craft-のアプリとの関係">Craft のアプリ</a>
</p>

<br>

<table>
  <tr>
    <td width="25%" valign="top">
      <h3>Encore と同じ場所に</h3>
      プロジェクト、メニュー、タイムライン、ビルドのパネル、モニター、メニュービューアー、フローチャート、プロパティ、レイヤー、ライブラリのパネル、メニューバー、プロジェクトのチェックの言葉を、Adobe Encore
      と同じに並べている。Encore でディスクを作っていた人は、すぐに始められる。
    </td>
    <td width="25%" valign="top">
      <h3>規格どおりのディスク</h3>
      DVD-Video と Blu-ray Disc（BDMV、HDMV のメニュー）を、公開の仕様からクリーンルームで書いている。ビルドの前にプロジェクトをチェックし、できたディスクはプレーヤーなしで検査でき、書き込んだディスクは読み戻して確かめる。
    </td>
    <td width="25%" valign="top">
      <h3>手元のファイルのまま、ほかに入れるものなし</h3>
      MP4、MOV、MKV、MXF、トランスポートストリーム、DV、WAV、FLAC、AC-3、PSD、SVG、字幕のファイルをそのまま読み込める。ディスクに合わないものは、DiscCraft
      の中のエンコーダーが変換する。ffmpeg もコーデックのパックも要らない。
    </td>
    <td width="25%" valign="top">
      <h3>スクリプトとエージェントから</h3>
      291 のコマンドのどれもが、画面、コマンドライン、JSON の制御チャネル、MCP サーバーから同じに動く。スクリプトや AI エージェントも、人と同じようにディスクを作れる。
    </td>
  </tr>
</table>

<br>

## 特長

絵は、そのために作ったプロジェクトを DiscCraft で開いたもの: 式から描いた 4 つの風景、それをつないだ映画、メインメニュー、シーンのメニュー、ポップアップメニュー、スライドショー。

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/menus-ja.png" alt="メニュービューアーのシーンのメニュー: 夜空の上に、夜明け、湖、砂丘、星空の 4 つのチャプターのサムネイルと、メインメニューのボタン。プロパティのパネルと、ボタンごとのグループのあるレイヤーのパネル" width="100%">
      <br>
      <sub>シーンのメニュー: チャプターごとのサムネイルと、メニューのレイヤー。</sub>
      <h3>メニュー</h3>
      静止画とモーションのメニューに、ボタン、ハイライト、リンク、既定のボタン、自動アクティブ、メニューの音声、終了時の動作とタイムアウト、チャプターインデックス。ライブラリのプリセット（何ページにもわたるチャプターのものも）か、自分の PSD ファイルと画像から始めて、画像とシェイプのレイヤー、ドロップシャドウ、ガイド、縦書きのテキストを足せる。
      <br><br>
      Photoshop で作ったメニューは PSD ファイルのまま読み込み、ボタンはレイヤーの名前から見つける。書き出すときも、テキストを編集できるレイヤー付きの PSD に。<b>オリジナルを編集</b> でメニューの PSD を
      PhotoCraft で開ける。
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/timeline-ja.png" alt="湖の場面の映画のタイムライン: 1 から 4 のチャプターの印、ビデオとオーディオのクリップ、日本語と英語の字幕トラック。上のモニターに湖と「朝の湖はしずか」の字幕" width="100%">
      <br>
      <sub>湖の場面の映画のタイムライン: チャプター、音声、2 つの言語の字幕。</sub>
      <h3>タイムライン、チャプター、字幕</h3>
      いくつものクリップをつないだ 1 つのタイトル、チャプターポイント、いくつもの言語のオーディオトラック、SRT、WebVTT、ASS / SSA、SCC、MCC、EBU STL、TTML、SAMI、VobSub、Blu-ray
      の <code>.sup</code> のファイルか、テレビの録画の中の
      DVB 字幕、文字多重放送、ARIB 字幕からの字幕トラック。
      <br><br>
      モニターで音と一緒に再生し、いくつものクリップをまとめてトリムしたり動かしたりでき、チャプターごとに終了時の動作を決められる。FilmCraft のシーケンスは、マーカーをチャプターポイントにして読み込む。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/flowchart-ja.png" alt="フローチャート: ディスクからメインメニューへ。本編を再生、シーン、ギャラリーのボタンが、映画、シーンのメニュー、スライドショーへ。シーンのメニューのボタンは映画のチャプターへ" width="100%">
      <br>
      <sub>フローチャート: ディスクからメインメニューへ、それぞれのボタンから行き先へ。</sub>
      <h3>目で見えるナビゲーション</h3>
      ファーストプレイ、タイトルボタン、リモコンのメニューボタン、ピックウィップで決めるリンク、プレイリストとチャプタープレイリスト、終了時の動作と上書き、ユーザー操作、ペアレンタルのレベル、リージョンコード。
      <br><br>
      フローチャートはディスク全体をファーストプレイから描き、まだどこからもつながっていないものはトレイに並ぶ。
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/preview-ja.png" alt="プロジェクトプレビューの窓: ファーストプレイからのディスクのメインメニューで、本編を再生がハイライトされ、下にリモコンのボタン" width="100%">
      <br>
      <sub>ファーストプレイからのプロジェクトプレビュー: メインメニューと、下のリモコン。</sub>
      <h3>ビルドする前にディスクを試す</h3>
      <b>ファイル ▸ プレビュー</b> で、プロジェクトをディスクとして、DiscCraft の中の DVD と Blu-ray
      のプレーヤーで再生する。リモコンの矢印、タイトルとメニューのボタン、音声と字幕のストリーム、チャプター、一時停止。タイトルは音と一緒に再生され、終わると終了時の動作へ進む。
      <br><br>
      変換するビデオはディスクと同じ画質で、インターレースのビデオはフィールドごとに見え、別のディスプレイに全画面でも出せる。ビルドしたディスクもモニターで再生できる。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/images/popup-ja.png" alt="メニュービューアーのポップアップメニュー「シーンの帯」: タイトルが流れる所を表す透明の市松の上に、下に沿って並ぶ 4 つのチャプターのサムネイル。プロパティのパネルのポップアップのタブで、Blu-ray ポップアップメニューとして設定がオン" width="100%">
      <br>
      <sub>映画のポップアップメニュー: 再生中のタイトルの上に開く、4 つの場面の帯。</sub>
      <h3>1080 までの Blu-ray Disc</h3>
      SD と HD のタイトル: 23.976 と 24 の 1080p、59.94、50、23.976、24 の 720p、59.94 と 50 の 1080i を、H.264 か
      MPEG-2 で。PG の字幕と、いつも出ているものも、タイトルの上にポップアップするものもある、静止画かモーションの IG のメニュー。
      <br><br>
      Blu-ray に合う H.264 は、変換せずにファイルからそのまま入れる。音声は 7.1 と 192 kHz までの LPCM、Dolby Digital、DTS。BD-25、BD-50、BDXL。
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/slideshow-ja.png" alt="スライドショー「ギャラリー」: スライドショーのパネルに 6 秒ずつの 4 枚のスライドと、音楽のトラックとスライドショーのオプション。上にフローチャートとプロジェクトのパネル" width="100%">
      <br>
      <sub>ギャラリー: 音楽に乗せた、6 秒ずつの 4 枚の絵。</sub>
      <h3>スライドショー</h3>
      手元の画像からのスライドに、Encore のトランジションとそのオプション、16 のズーム付きのパン、長さを合わせられるサウンドトラック、手動で進める形、字幕にできるスライドの名前と説明。
      <br><br>
      PNG、JPEG、PSD、TIFF、HEIC、AVIF、WebP などの画像はプロファイルのとおりの色で読み込み、SVG は表示する大きさで描くので、輪郭がぼやけない。
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/quality/smithy-source.png" alt="鍛冶屋の映像の一部: 元の映像" width="49%">
      <img src="docs/quality/smithy-bluray-disccraft.png" alt="同じ所を DiscCraft で作った Blu-ray Disc" width="49%">
      <img src="docs/quality/smithy-bluray-ffmpeg.png" alt="同じ所を ffmpeg の既定の設定で作ったもの" width="49%">
      <img src="docs/quality/smithy-bluray-ffmpeg-best.png" alt="同じ所を ffmpeg のいちばんよい設定で作ったもの" width="49%">
      <br>
      <sub>8 Mbit/s の Blu-ray Disc の 1 フレーム: 元の映像、DiscCraft（−9.4 %）、ffmpeg の既定の設定（−11.0 %）、ffmpeg のいちばんよい設定（−11.2
      %）。数字は元の映像からの VMAF の下がり。<br>映像: SVT Open Content Video Test
      Suite 2022、© Sveriges Television AB、CC BY 4.0。</sub>
      <h3>画質</h3>
      DiscCraft の MPEG-2 のエンコーダーと、Blu-ray のための craft-video の H.264 のエンコーダーは、ディスクを埋めるようにビットを分ける。トレリス量子化、動きで選ぶ B
      ピクチャの数、インターレースのビデオのフレームかフィールドの符号化、2 パスと同じように先にクリップ全体を見る 1 パス。
      <br><br>
      測った場合の多くで、同じビットレートの ffmpeg のいちばんよい設定より、元の映像に近いディスクになった。数字と絵は
      <a href="docs/quality.ja.md">比べ</a> に。
    </td>
    <td width="50%" valign="top">
      <img src="docs/images/check-ja.png" alt="Blu-ray のフォルダーに設定し、23 GiB のうち 89 MiB を使うビルドのパネルと、すべての項目に印があり、0 個の項目が見つかったプロジェクトをチェックの窓" width="100%">
      <br>
      <sub>ビルドのパネルとプロジェクトのチェック。何も見つからなかった。</sub>
      <h3>チェック、ビルド、書き込み</h3>
      <b>プロジェクトをチェック</b> は、うまくいかないことを項目ごとに、Encore の言葉で並べる。そのあと、
      <code>VIDEO_TS</code> か <code>BDMV</code> のフォルダー、ISO イメージ、プレス用の DDP イメージ、Windows
      ではディスクにビルドする。書き込みの速さ、何枚か続けての書き込み、書き換えられるディスクの消去、読み戻しての確かめもできる。
      <br><br>
      レイヤーブレークのある DVD-5 と DVD-9、BD-25、BD-50、BDXL、容量のメーター、ビデオの横に置くコンピューター用のファイル、印刷できるディスクのための DesignCraft の書類のレーベル。
    </td>
  </tr>
</table>

<br>

## できることの一覧

<table>
  <tr>
    <td width="33%" valign="top">
      <h4>DVD-Video</h4>
      MPEG-2（720、704、352 の幅）と MPEG-1 のビデオ、LPCM（96 kHz、24 ビットまで）、AC-3、DTS、MPEG-1 Layer II（PAL）の音声を、そのまま入れるか MPEG-2 に変換する
      · NTSC と PAL、4:3 と 16:9 · いくつものクリップからのタイトル、チャプター、いくつものオーディオトラック、カラーセットとカラーグループのある字幕 · リージョンコード ·
      プレイリストとチャプタープレイリスト · <code>VIDEO_TS</code> のフォルダー、ISO イメージ、DDP イメージ、レイヤーブレークのある DVD-9
    </td>
    <td width="33%" valign="top">
      <h4>Blu-ray Disc</h4>
      BDMV のフォルダーと ISO イメージ · SD のビデオ（720×480 と 720×576）は MPEG-2 か、ディスクのコーデックの設定で
      H.264 · HD のビデオ: 1080p 23.976 / 24 と 720p 59.94 / 50 / 23.976 / 24 は H.264、1080i 59.94 / 50 は MPEG-2 かインターレースの
      H.264 で、タイトル、字幕、メニュー、ポップアップも HD の大きさ · 29.97 と 25 fps の素材は、その速さのまま
      1080i 59.94 / 50 に · Blu-ray に合う <code>.m2ts</code>、<code>.mkv</code>、<code>.mp4</code>、<code>.mov</code> の
      H.264 は、インターレースの 1080i も、フレームレートがディスクとちょうど同じならそのまま入れる（23.976 のディスクの
      24 fps は変換する）。ソースのファイルから直接読むので、ビデオと同じ大きさの作業場所は要らない · ディスクのパネルで、そのまま入れられないクリップを変換する代わりに、またはビデオの終わりを越える音を切る代わりに、ビルドを止められる ·
      7.1 と 192 kHz、24 ビットまでの LPCM（まるごと使う FLAC のサウンドトラックも LPCM で入る）、AC-3、DTS · PG の字幕、IG
      のメニュー（いつも出ているものとポップアップ、モーションメニューも）、ユーザー操作（UO マスク）
    </td>
    <td width="33%" valign="top">
      <h4>素材</h4>
      ビデオ: MP4、MOV、MKV、MXF、MPEG のプログラムストリームとトランスポートストリーム、m2v、DV など · 音声: WAV、AC-3、MP3、AAC、AIFF、FLAC など · 画像:
      PNG、JPEG、PSD、TIFF、HEIC、AVIF、WebP など（プロファイルのとおりの色で）と、表示する大きさで描く SVG · 字幕: SRT、WebVTT、ASS
      / SSA、SCC、MCC、EBU STL、TTML、SAMI、タイムコード付きのテキスト（UTF-8、UTF-16、Shift_JIS）、VobSub と Blu-ray の <code>.sup</code>
      の絵の字幕、テレビの録画の中の DVB 字幕、文字多重放送、ARIB 字幕 · Craft の書類: FilmCraft のシーケンス（<code>.fcproj</code>）、SoundCraft
      のセッション（<code>.scraft</code>）、EffectCraft のプロジェクト（<code>.ecproj</code>） · 何時間もの、何十 GB もの動画も、読み込んですぐに使える ·
      <b>Blu-ray から DVD へ</b>: <b>ファイル ▸ 読み込み ▸ Blu-ray…</b> で、暗号化されていない
      Blu-ray のプレイリスト（クリップ、チャプター、LPCM、AC-3、DTS の音声、Dolby TrueHD の中の Dolby
      Digital、字幕）をタイムラインに、メニューを同じチャプターにつながる同じボタンのモーションメニューにして、そのまま DVD にビルドできる
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>メニュー</h4>
      ボタンの配置（いくつも選ぶ、揃える、等間隔に並べる、重なりの順、コピーと貼り付け） · ピックウィップのリンク ·
      既定のボタンと自動アクティブ · 色、画像、ビデオの背景と、メニューの音声 · 終了時の動作と長さ ·
      チャプターインデックス · ライブラリのプリセット、何ページにもわたるチャプターのテンプレート、PSD と画像のファイルやフォルダーからのライブラリの項目 · ドロップシャドウ、反転、回転のできる画像とシェイプのレイヤー ·
      ガイド · 縦書きのテキスト · テキストのサブピクチャの作成 · モーションメニュー · レイヤーの名前からボタンを見つける PSD の読み込みと、テキストを編集できるレイヤー付きの PSD の書き出し
    </td>
    <td width="33%" valign="top">
      <h4>タイムライン</h4>
      落としたクリップは今までのクリップのあとに、つなぎ目にチャプター付きで入る · そのまま入る MPEG-2 は GOP の頭でトリムし、変換の要る素材と HD はビルドのときにつないでフレーム単位でトリムする ·
      チャプターポイント · オーディオと字幕のトラック · タイムラインのカラーセットが字幕の色を決める · 字幕のクリップは、Encore と同じく 1 つずつ削除、切り取り、コピー、貼り付けができ、自分のテキストの枠を持つ ·
      静止画のクリップ · 音だけのタイムライン · いくつものクリップをまとめて移動、トリム、削除 · 終了時の動作（チャプターごとにも） · リモコンのメニュー ·
      音付きの再生（Space。トラックのヘッダーのスピーカーで、モニターが鳴らすオーディオトラックを選ぶ。絵をデコードできないビデオも音は鳴り、モニターがわけを言う） · モニターは裏でデコードするので、再生ヘッドをドラッグしても画面が止まらない
    </td>
    <td width="33%" valign="top">
      <h4>ナビゲーションとプレビュー</h4>
      ファーストプレイ · タイトルボタン · リモコンのメニュー · リンク · フローチャート · プレイリストとチャプタープレイリスト · Encore のトランジションとそのオプション、16
      のズーム付きのパン、字幕にできるスライドの名前と説明のあるスライドショー · DiscCraft の中のプレーヤーでのプロジェクトプレビュー:
      リモコンの矢印、タイトルとメニュー、音声と字幕、チャプター、一時停止。タイトルは絵と音で再生され、終わると終了時の動作へ進む。変換するビデオはディスクの画質で、インターレースのビデオはフィールドごとに。別のディスプレイに全画面でも · ビルドしたディスクもモニターで再生できる
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h4>変換</h4>
      ディスクに合わない素材はビルドのときに変換し、プロジェクトのファイルの横の <code>&lt;プロジェクト名&gt;.cache</code>
      に置くので、出力先にはディスクだけができる（<code>build --cache &lt;フォルダー&gt;</code> で共有のフォルダーに置ける）· 音声は Dolby Digital（AC-3）に、ステレオは 192
      kbit/s、5 から 8 チャンネルの音は 448 kbit/s の 5.1 で · ディスクに収まるようにビットレートを分ける ·
      いくつもの素材を同時に変換する（MPEG-2 のエンコーダーはマクロブロックの行ごとに全部のコアで、AC-3 は区切って全部のコアで） · <b>今すぐトランスコード</b> でビルドの前に裏で変換できる · Encore
      の画質のプリセット（VBR の 1 パスと 2 パス、CBR）と自分のプリセット、素材ごとの設定と「オリジナルに戻す」 · 23.976
      の素材の 3:2 プルダウン · Windows では HD の H.264 をグラフィックスカードのエンコーダーで（環境設定） · DVD のオープン GOP · <b>最高レンダリング画質を使用する</b>（Lanczos
      の拡大縮小と、前後のフレームを見るインターレース解除）は既定でオン
    </td>
    <td width="33%" valign="top">
      <h4>出力と書き込み</h4>
      DVD-5 / DVD-9、BD-25 / BD-50、BDXL（100 GB の 3 層、128 GB の 4 層） · 容量のメーター · DVD-ROM と BD-ROM
      のコンテンツ（ビデオの横に置くコンピューター用のファイル） · フォルダー、ISO イメージ、DVD をプレスするための
      DDP イメージ · Windows では、ビルドのパネルの <b>DVD ディスク</b> と <b>Blu-ray ディスク</b>
      の出力でディスクに書き込む（書き込みの速さ、枚数、書き換えられるディスクの消去、読み戻しての確かめ） · コマンドラインの
      <code>recorders</code> と <code>burn</code> · 印刷できるディスクのレーベルを DesignCraft の書類で（DesignCraft がないときは PhotoCraft で開ける PSD ファイルで）
    </td>
    <td width="33%" valign="top">
      <h4>作業の場所</h4>
      Encore と同じ配置とメニューバー: プロジェクト、メニュー、タイムライン、ビルドのタブ、モニター、メニュービューアー、フローチャート、プロパティのパネル、レイヤーとライブラリのパネル、タイムラインビューアー ·
      タブはドラッグで並べ替え、移動、分割、フローティングでき、× で閉じてウィンドウのメニューで開き直せる · 並びは名前を付けたワークスペースとして保存できる · プロジェクトのパネルの右クリックのメニューは Encore
      と同じ並び（まだ作っていない行は灰色） · 自動保存と、思わぬ終わり方のあとの作業の復元 · ダブルクリックしたプロジェクトは、動いている
      DiscCraft で開く · 1 つの操作は 1 回で取り消せる · 英語と日本語 · ほかの Craft のアプリと共通の画面のテーマ
    </td>
  </tr>
</table>

<br>

## 規格どおりのディスク

DiscCraft は、ビデオと音声のストリームから、ナビゲーション、それを包むファイルシステムまで、ディスクのどの部分も自分で書く。公開の仕様と公開の資料だけから、クリーンルームで作っている:
ほかのディスクのツールのコードは読まず、写さず、ほかのプログラムは、DiscCraft が書いたものを確かめるために外から使うだけ。

- **ビルドの前:** <b>プロジェクトをチェック</b>
  は、リンク、終了時の動作と上書き、ファーストプレイとタイトルボタン、メニューごとの大きさ、重なったボタン、ディスクの上限を超えるビットレート、はみ出す字幕とあいだの空く字幕、ディスクの容量、見つからない素材などを見て、見つけたものを項目ごとに、Encore の言葉でまとめる。
- **ビルドせずに:** プロジェクトプレビューが、DiscCraft の中の DVD と Blu-ray（HDMV）のプレーヤーでプロジェクトを再生する。
- **ビルドのあと:** ビルドのパネルの <b>シミュレート</b> が、そのプレーヤーを、ビルドした DVD
  のたどり着けるすべての状態で動かして、行き止まりと堂々めぐりを探し、ディスクの構造を検査する。<code>disccraft-cli check-disc</code> は、同じ検査をプロジェクトなしでフォルダー、ISO
  イメージ、DDP イメージに行い、壊れた参照や範囲の外のものを、ファイルとその中の場所と一緒に並べる。Blu-ray Disc では、<code>--streams</code> がビデオを終わりまで読み、プレーヤーのデコーダーが求めるとおりかも確かめる。
- **書き込みのあと:** ディスクを読み戻して、書いたものと比べる。
- **確かめた所:** Windows x64 で、ffmpeg と ffprobe、VLC、Windows の ISO イメージのマウント、DVD と Blu-ray の
  ISO イメージを PowerDVD で、それと DiscCraft 自身の検査。家庭用のプレーヤーでの再生は、まだ記録していない。

<br>

## エージェントのために

操作はどれも 1 つのエンジンのコマンドで、その数は 291。画面、コマンドライン、JSON の制御チャネル、MCP サーバーのどこからでも同じに動く。手でできることは、スクリプトからも AI エージェントからもできる。

スクリプトは 1 行に 1 つのコマンド。この `make-film.jsonl` は、`film.mp4` と 1 つのボタンのメニューの DVD を作る（1、2、3 は、前のコマンドがビデオ、タイムライン、メニューに付けた ID）:

```
{"command": "file.new", "params": {"kind": "dvd", "standard": "ntsc"}}
{"command": "asset.import", "params": {"path": "film.mp4"}}
{"command": "timeline.create", "params": {"asset": 1, "name": "Film"}}
{"command": "menu.create", "params": {"name": "Main Menu"}}
{"command": "menu.addButton", "params": {"menu": 3, "label": "Play Film", "target": {"timeline": 2}}}
{"command": "timeline.setEndAction", "params": {"timeline": 2, "target": "lastMenu"}}
{"command": "nav.setFirstPlay", "params": {"target": {"menu": 3}}}
```

```sh
# スクリプトからプロジェクトを作り、ディスクにする
disccraft-cli run film.dcproj make-film.jsonl
disccraft-cli build film.dcproj --iso film.iso

# プロジェクトにコマンドを 1 つ。答えは JSON
disccraft-cli exec film.dcproj project.check

# できたディスクをプレーヤーなしで検査する（--streams で Blu-ray Disc のビデオも読む）
disccraft-cli check-disc film.iso

# すべてのコマンドと、そのパラメーター
disccraft-cli commands --json

# 標準入出力の MCP サーバー。使えるのは 1 つのフォルダーだけ
disccraft-cli mcp --automation-read-root ./discs --automation-write-root ./discs
```

MCP サーバーのツールは、<code>disccraft_commands</code>（コマンドの一覧）、<code>disccraft_execute</code>（コマンドを実行）、<code>disccraft_inspect</code>（プロジェクトとチェックの結果）の 3 つ。ツールが読み書きしてよいフォルダーを指定しないと起動せず、その外のファイルは断る。<code>--bridge</code> を付けると、代わりに開いている DiscCraft の窓を動かし（<code>disccraft --control</code> とセッションのトークンで）、<code>disccraft_screenshot</code> が増える。くわしくはマニュアルの [20. コマンドラインとスクリプト](docs/manual/ja/20-command-line.md) と
[21. AI エージェントから使う](docs/manual/ja/21-mcp.md) に。すべてのコマンドは
[25. コマンドの一覧](docs/manual/ja/25-commands.md) に並んでいる。

<br>

## 中のしくみ

- **エンジンが先:** プロジェクトのモデルとコマンドのエンジンの上に、薄い egui の画面。クレートは層に分かれ、ビルドのときに検査する。画面より下の層は、窓のライブラリを使わない。
- **自分で書く形式:** DiscCraft のクレートが、MPEG-2 のビデオ、プログラムストリーム、サブピクチャ、IFO のファイル、MPEG-2 のトランスポートストリーム、BDMV、PG と IG、UDF と
  ISO 9660、DDP を書き、DV、FFV1、H.263、可逆圧縮のコーデックを読む。H.264 と AC-3 は、Craft
  のアプリが共有するライブラリの craft-libs から。
- **落ちない:** テストの外で panic しない。ファイルから来る数は敵対的に扱い、ジョブは、失敗してもクラッシュせずにエラーとして知らせる形で動く。<code>unsafe</code> のコードは、OS
  のインターフェースのための 1 つのクレートだけ。
- **ffmpeg はテストだけ:** テストは、素材を作り、DiscCraft が書いたものを確かめるために ffmpeg と ffprobe を使う。DiscCraft そのものは、呼ばない、リンクしない、同梱しない。
- **テスト:** 5,300 本を超えるテスト。作った素材からディスクをビルドして外のデコーダーで確かめるもの、プレーヤーですべての状態をたどるもの、画面を通して歩くもの、すべてのコマンドに敵対的な値を渡すものなど。

<details>
<summary>クレート</summary>

```
DiscCraft/
├─ apps/
│  ├─ disccraft/     （アプリ）
│  └─ disccraft-cli/ （コマンドラインと MCP サーバー）
├─ crates/
│  ├─ mpeg2venc/     （MPEG-2 のビデオのエンコーダー。メインプロファイル、メインレベル）
│  ├─ ac3enc/        （Dolby Digital。craft-audio を通して）
│  ├─ psmux/         （MPEG-2 のプログラムストリーム）
│  ├─ spu/           （DVD のサブピクチャ）
│  ├─ ifo/           （DVD のナビゲーションのファイル）
│  ├─ m2tsmux/       （Blu-ray の MPEG-2 のトランスポートストリーム）
│  ├─ bdmv/          （Blu-ray のナビゲーションのファイル）
│  ├─ pgs/           （Blu-ray の PG の字幕と IG のメニュー）
│  ├─ udf/           （UDF 1.02 と 2.50 と ISO 9660、その読み戻し）
│  ├─ ddp/           （DDP イメージ）
│  ├─ dv/            （DV）
│  ├─ ffv1/          （FFV1）
│  ├─ h263/          （H.263）
│  ├─ lossless/      （QuickTime Animation、HuffYUV、UT Video）
│  ├─ project/       （プロジェクトのモデル）
│  ├─ vm/            （DVD と HDMV のプレーヤー）
│  ├─ menu/          （メニューを描く）
│  ├─ motion/        （EffectCraft との連携）
│  ├─ photo/         （PhotoCraft との連携: PSD など）
│  ├─ sound/         （SoundCraft との連携）
│  ├─ film/          （FilmCraft との連携）
│  ├─ nav/           （ナビゲーション）
│  ├─ transcode/     （素材の変換）
│  ├─ check/         （プロジェクトのチェック）
│  ├─ dvd/           （DVD のビルド）
│  ├─ bd/            （Blu-ray Disc のビルド）
│  ├─ build/         （ビルド）
│  ├─ engine/        （コマンド）
│  ├─ ui-egui/       （画面）
│  ├─ automation/    （制御チャネル）
│  ├─ platform/      （OS）
│  └─ test-support/  （テストだけ）
├─ assets/
├─ docs/
└─ xtask/
```

</details>

<br>

## 使い始める

いちばん簡単なのは、[最新のリリース](https://github.com/mOqOm/DiscCraft/releases/latest) のパッケージ（[ダウンロード](#ダウンロード)）。自分でビルドするには、Rust 1.95
以降（rustup）が要る:

```sh
git clone https://github.com/mOqOm/DiscCraft
cd DiscCraft
cargo run --release -p disccraft                 # アプリ
cargo build --release -p disccraft-cli           # コマンドライン（target/release に）
cargo xtask test                                 # テスト
```

`cargo xtask ci` は、変更が通らなければならない検査を全部回す: 整形、clippy、テスト、クレートの層、素材のライセンス、改行、デザインシステム、マニュアル、クレートのライセンス。`cargo xtask` でほかの道具が並ぶ。

Linux では、再生の音（cpal）に ALSA の開発用パッケージが要る（Debian と Ubuntu は `libasound2-dev`、Fedora は
`alsa-lib-devel`）。ffmpeg と比べるテストは、ffmpeg がなければ飛ばす。リリースのビルドは、画面の書体にない文字（アラビア文字、タイ文字、ヘブライ文字など）のために
[craft-fonts](https://github.com/storytold/craft-fonts)（OFL-1.1）の書体を埋め込む。自分のビルドにも入れるには `DISCCRAFT_FONTS_DIR`
にその写しを指定し、なければ OS の書体を使う。

まずはユーザーマニュアルの [3. はじめての DVD を作る](docs/manual/ja/03-tutorial.md) から。

> [!IMPORTANT]
> **DiscCraft はアルファ版。** 今でもメニュー付きの DVD-Video と Blu-ray Disc を作れるが、どこまで来ているかをはっきり書いておく:
>
> - **確かめたのは Windows x64 だけ。** macOS、Linux、Arm の Windows のパッケージは、自動でビルドしてパッケージにしただけで、画面を出して使ったことも、作ったディスクを確かめたこともない。
> - **確かめたのはコンピューターで。** ディスクは [上](#規格どおりのディスク) のツールとプレーヤーで確かめている。家庭用のプレーヤーでの再生は、まだ記録していない。
> - **ディスクへの書き込みは Windows だけ。** 本物のドライブで試したのは DVD-R、DVD-RW、DVD+R DL、BD-RE
>   のディスクで、ほかの種類はまだ。macOS と Linux では、フォルダーか ISO イメージにして、ほかのソフトで書き込む。
> - **まだないもの:** 4K の Ultra HD Blu-ray（3840×2160、HEVC、HDR10、BD-66 と BD-100）は予定している。変換をもっとグラフィックスカードの中で済ませることも: 今は Windows
>   の NVIDIA のカードでの、MP4、MOV、MKV、トランスポートストリームの H.264 と HEVC（インターレースのものも）で、MPEG-2 と、DVD のエンコーダーの動きの探索はまだ。
> - **予定していないもの:** コピーガード（CSS、AACS など。ライセンスが要る。リージョンコードのフラグだけは決められる）、BD-J（Java）のメニュー（Blu-ray のメニューは HDMV）、DTS、Dolby TrueHD、DTS-HD へのエンコード（ファイルの DTS はそのまま入る）、ビデオの編集（それは FilmCraft で）。
> - **ほかを待っているもの:** インターレースの H.264（MBAFF）は、craft-libs の craft-video の DiscCraft のフォークからで、craft-libs
>   に送ってマージを待っている。
>
> 動いた / 動かなかったの報告を [Issues](https://github.com/mOqOm/DiscCraft/issues) で歓迎する。できないことは
> [22. 上限と決まり](docs/manual/ja/22-limits.md) に並べている。

<br>

## ドキュメント

- [ユーザーマニュアル](docs/manual/ja/README.md): 章に分け、画面の絵付き（[English](docs/manual/en/README.md)）。各リリースには PDF も
- [版ごとの変更](CHANGELOG.ja.md)（[English](CHANGELOG.md)）
- [画質と音質](docs/quality.ja.md): DiscCraft のディスクを、元の素材とほかのツールと比べたもの（[English](docs/quality.md)）
- [Blu-ray にそのまま入れる形式を増やすとき](docs/bluray-format-qualification.ja.md):
  そのような変更のチェックリスト（[English](docs/bluray-format-qualification.md)）
- 残りの課題と予定: [Issues](https://github.com/mOqOm/DiscCraft/issues)（英語と日本語）
- [セキュリティの問題の報告](SECURITY.ja.md)（[English](SECURITY.md)）

人が読むドキュメントは英語と日本語がある: 拡張子だけのファイル名（`docs/quality.md`）が英語版、`.ja` を付けたファイル名（`docs/quality.ja.md`）が日本語版で、それぞれの先頭にもう片方へのリンクがある。

<br>

## ダウンロード

どの [リリース](https://github.com/mOqOm/DiscCraft/releases) にも、GitHub のランナーでビルドしたパッケージがある。最新のものは
[こちら](https://github.com/mOqOm/DiscCraft/releases/latest)。開発者の証明書での署名は、まだしていない。

### Windows

| ビルド | インストーラー | ポータブル（インストール不要） |
|---|---|---|
| x64 | `disccraft-<版>-windows-x64.msi` | `disccraft-<版>-windows-x64-portable.zip` |
| Arm64 | `disccraft-<版>-windows-arm64.msi` | `disccraft-<版>-windows-arm64-portable.zip` |

インストーラーの初回に、Windows の SmartScreen が確認を求める。プログラムは、Windows にないものを必要としない:
Visual C++ のランタイムはプログラムの中にある（0.1.0-alpha.30 までは Microsoft の Visual C++ 再頒布可能パッケージが要り、ないと起動しなかった）。ハードウェアエンコーダーを動かす Media
Foundation（N エディションの Windows では、メディア機能パックを入れたときだけある）は、あるときだけ使う。`disccraft-cli.exe` は `disccraft.exe` の横にある（インストールしたときは
`C:\Program Files\DiscCraft`）。

### macOS（Apple シリコンと Intel を 1 つに）

| もの | ファイル |
|---|---|
| アプリ（DiscCraft.app） | `disccraft-<版>-macos-universal.dmg` |
| コマンドライン | `disccraft-cli-<版>-macos-universal.zip` |

初回は Gatekeeper に止められる: 右クリックの「開く」で開くか、`xattr -d com.apple.quarantine` で印を外す。

### Linux

| 形式 | x86_64 | aarch64 | riscv64 |
|---|---|---|---|
| AppImage（更新用の `.zsync` つき） | `disccraft-<版>-linux-x86_64.AppImage` | `disccraft-<版>-linux-aarch64.AppImage` | |
| Flatpak | `disccraft-<版>-linux-x86_64.flatpak` | `disccraft-<版>-linux-aarch64.flatpak` | |
| Debian、Ubuntu | `disccraft-<版>-linux-x86_64.deb` | `disccraft-<版>-linux-aarch64.deb` | `disccraft-<版>-linux-riscv64.deb` |
| Fedora、openSUSE | `disccraft-<版>-linux-x86_64.rpm` | `disccraft-<版>-linux-aarch64.rpm` | `disccraft-<版>-linux-riscv64.rpm` |
| Arch | `disccraft-<版>-linux-x86_64.pkg.tar.zst` | `disccraft-<版>-linux-aarch64.pkg.tar.zst` | |
| tar | `disccraft-<版>-linux-x86_64.tar.gz` | `disccraft-<版>-linux-aarch64.tar.gz` | `disccraft-<版>-linux-riscv64.tar.gz` |

`.deb`、`.rpm`、Arch のパッケージは、DiscCraft に要るライブラリ（ALSA、X11、Wayland、EGL）も一緒に入れ、Vulkan と日本語の書体を推奨する。AppImage と tar
はシステムのものを使い、入っていないことのあるもの（`libxkbcommon-x11` とそれに要るもの、`libwayland-egl`）は写しを持っている。ウィンドウが出ないときは端末から起動すると、足りないパッケージを知らせる。

AppImage は 2 つの名前で置いている。`disccraft-<版>-<アーキテクチャ>.AppImage` と、名前に `linux` の付く同じファイルで、
**ヘルプ ▸ 更新を確認…** が探すのは後のほう。最初の引数に `disccraft-cli` を付けるとコマンドラインが動く。どの
AppImage の先頭にも、残りをマウントする、DiscCraft のものではない小さなプログラム（AppImage のランタイム）が付いている。その中に、ランタイムの作者が変えた、LGPL-2.1 の libfuse
が入っている。ライセンスは [NOTICE](NOTICE) に、ソースは各リリースにある。

### 各リリースのほかのもの

| ファイル | 中身 |
|---|---|
| `disccraft-<版>-manual-en.pdf`、`disccraft-<版>-manual-ja.pdf` | ユーザーマニュアル |
| `disccraft-<版>-comparisons-en.pdf`、`disccraft-<版>-comparisons-ja.pdf` | 画質と音質の比べ |
| `disccraft-<版>-appimage-runtime-source.tar.gz` | AppImage のランタイムのソース。DiscCraft を使うのには要らない |
| `disccraft-symbols-<版>-<システム>.tar.xz` | Linux と macOS のプログラムの記号。DiscCraft を使うのには要らない: 開発者が、落ちたときの記録の場所を引く |
| `SHA256SUMS.txt` | どのファイルの SHA-256 も |

<br>

## Craft のアプリとの関係

DiscCraft は独立したプロジェクト。Craft のアプリが共有するライブラリの [craft-libs](https://github.com/storytold/craft-libs)
と、[FilmCraft](https://github.com/storytold/filmcraft) のクレートの上に作っていて、次のアプリのファイルを扱える:

| アプリ | DiscCraft でできること |
|---|---|
| [FilmCraft](https://github.com/storytold/filmcraft) | `.fcproj` のプロジェクトのシーケンスを、マーカーをチャプターポイントにしてタイムラインとして開く。<b>オリジナルを編集</b> でビデオをそこで開く |
| [PhotoCraft](https://github.com/storytold/photocraft) | PSD ファイルからのメニューと画像。<b>オリジナルを編集</b> で画像やメニューの PSD をそこで開く |
| [SoundCraft](https://github.com/storytold/soundcraft) | `.scraft` のセッションを音声の素材に。<b>オリジナルを編集</b> でそこで開く |
| [EffectCraft](https://github.com/storytold/effectcraft) | `.ecproj` のコンポジションをビデオに。モーションメニューの背景には <b>メニュー ▸ EffectCraft のコンポジションを作成…</b> |
| [DesignCraft](https://github.com/storytold/designcraft) | 印刷できるディスクのレーベルを、DesignCraft の書類で |

<details>
<summary>DiscCraft が使う FilmCraft と craft-libs のクレート</summary>

FilmCraft（MIT OR Apache-2.0）のクレートを、FilmCraft 自身のリポジトリから git の依存として（決めたリビジョンで）使う。使うクレートは [NOTICE](NOTICE) に載せている。

| クレート | 使い道 |
|---|---|
| filmcraft-time | 整数の tick での正確な時間 |
| filmcraft-geom | 座標と矩形 |
| filmcraft-color | 色の変換 |
| filmcraft-bitstream | ビットの読み書き |
| filmcraft-frame | フレーム |
| filmcraft-media | 素材のメディアの読み込み |
| filmcraft-codecs | MP4、MOV、MKV、MXF、MPEG-TS、PS などのデコード |
| filmcraft-text | メニューのテキストの描画 |
| filmcraft-audio-dsp | ラウドネスの測定と正規化 |
| filmcraft-project、filmcraft-format | FilmCraft のプロジェクト（`.fcproj`）の読み込み: シーケンスのマーカーがチャプターポイントになる |

FilmCraft のクレートは、ビデオと音声のデコードなどに craft-libs のクレート（MIT OR Apache-2.0）を使っている。DiscCraft が使う craft-libs のクレート:

| クレート | 使い道 |
|---|---|
| craft-audio | 変換した音を Dolby Digital にする AC-3 のエンコーダーと、AIFF、AAC、MPEG オーディオ、AC-3、FLAC のファイルを少しずつ読むデコーダー |
| craft-video | Blu-ray のビデオの H.264 のエンコーダー（前は FilmCraft の filmcraft-h264enc）。テストでは MPEG-2 のデコーダーも使い、MPEG-2 のエンコーダーの出力を確かめる |
| craft-media | MPEG-2 のプログラムストリームとトランスポートストリーム、Matroska、MP4、MXF（その DV のフレーム）を読み、ディスクに合うビデオと音声を変換せずに取り出す |
| craft-ui | パネルとワークスペースのドッキング |
| craft-captions | ASS / SSA、SCC、MCC、EBU STL、TTML / DFXP、SAMI の字幕のファイル |
| craft-mcp-server、craft-mcp | `disccraft-cli mcp` の MCP サーバーと、そのツールが読み書きしてよいフォルダー |
| craft-theme-store | ほかの Craft のアプリと共通の画面のテーマ |
| craft-sniff | 読み込んだファイルの種類を先頭のバイトから |
| craft-settings | 設定のファイル（`config.toml`） |
| craft-dialogs | フレームを止めない OS のファイルのダイアログ |
| craft-update | **ヘルプ ▸ 更新を確認…**: 新しいリリースを見つけ、ダウンロードし、インストールする |
| craft-color-ui | ほかの Craft のアプリと同じ色のウェルとカラーピッカー |
| craft-automation | Craft のアプリが共有する `disccraft --control` の制御チャネル: `disccraft-cli mcp --bridge`、スクリプト、テストが、クリックとキーで窓を動かす |
| craft-ipc | あとから起動したものが、プロジェクトを動いている DiscCraft に渡す |
| craft-platform | 自動保存と保存していない作業の復元、ログのファイルと落ちたときの記録 |
| craft-gpu-yuv | グラフィックスカードでの絵の拡大縮小と変換 |
| craft-fonts-build | ビルドが craft-fonts の書体を埋め込み、craft-ui の書体の並びが Encore の書体の下に置く |
| craft-psd、craft-media-testkit | テストだけ: PSD ファイルを書く、ffmpeg と比べるテストのために ffmpeg と ffprobe を見つける |
| craft-design-lint | ビルドの道具だけ: Craft のアプリのデザインシステムの検査（`cargo xtask design`） |

リリースのビルドは、画面の書体にない文字（アラビア文字、タイ文字、ヘブライ文字、記号など）のために
[craft-fonts](https://github.com/storytold/craft-fonts)（OFL-1.1）の書体を埋め込む。[NOTICE](NOTICE) に、そのライセンスと一緒に並べている。

ここに書いた craft-libs のクレートは、DiscCraft の craft-libs
のフォーク（[mOqOm/craft-libs](https://github.com/mOqOm/craft-libs)、決めたリビジョン）から使う。フォークには、まだ craft-libs
にマージされていない作業を足していて、そのほとんどはプルリクエストとして送っている: インターレース、4:2:2、10 ビットの H.264、H.264 と AC-3 の画質と音質、メディアの読み手の直し、craft-libs
のメンテナーによるメニューの直し（灰色の項目の文字を押しても何もしない）。

</details>

<br>

## ライセンスと表示

DiscCraft は [MIT](LICENSE-MIT) か [Apache-2.0](LICENSE-APACHE) のどちらかを選べるデュアルライセンス。特に書いていない限り、このリポジトリへの貢献も同じデュアルライセンスで提供されるものとする。

DiscCraft に入っている、ほかの人が作ったものは [NOTICE](NOTICE) に表示している。どのダウンロードにも、そのプログラムに入っているすべての Rust のクレートのライセンスをまとめた
THIRD-PARTY-LICENSES.txt がある。画像、アイコンなどの素材は、作者、入手元、ライセンスと一緒に [ATTRIBUTION.md](ATTRIBUTION.md) に並べている。このページの画面の絵は
DiscCraft のもの（[docs/images](docs/images/LICENSE.txt)）、画質の比べは SVT の映像から CC BY 4.0 で作ったもの（[docs/quality](docs/quality/LICENSE.txt)）。

<sub>「DVD」と「Blu-ray Disc」は形式を説明するためだけに使い、ロゴは使っていない。Adobe、Encore、Photoshop は、米国その他の国における Adobe の商標または登録商標。DiscCraft は
Adobe とは関係がない。</sub>
