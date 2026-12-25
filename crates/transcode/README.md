# disccraft-transcode

素材を読み、DVD / Blu-ray に入る形（MPEG-2 / H.264 の映像、WAV の音声）に変換する。Blu-ray を読み込むときに、
ディスクのクリップからストリームを取り出すのもここ（字幕 `bd_subtitles`、音声 `bd_dts` / `bd_ac3`）。

各モジュールの資料と確かめ方は、そのモジュールの先頭のコメントに書く。Blu-ray の音声の取り出しは次のとおり。

- DTS のコア（M6.591、`bd_dts`）: ETSI TS 102 114 V1.2.1 の 5.3（コアのフレームの見出し: 同期語 7FFE8001、FTYPE、
  SHORT、CPF、NBLKS、FSIZE、SFREQ の Table 5.5）と 7（拡張のサブストリーム。読み飛ばす）。
- ビデオに入った DTS（M6.1040、`dts`。フレームを見つけるのと無音のフレームは `disccraft-psmux` の `es::dts`）: 同じ V1.2.1 の 5.3〜5.5
  （AMODE の Table 5.4、LFF、5.4.1 の ABITS: 0 はその帯域にサンプルがない）と、V1.4.1 の 7.4.1（拡張のサブストリームの見出し:
  UserDefinedBits 8、nExtSSIndex 2、bHeaderSizeType 1、見出しの大きさ 8 / 12、フレームの大きさ 16 / 20 ビット）。どちらも ETSI の
  サイトで無料で公開されている。入れ物を読むのは craft-media（公開 API だけ）。他の実装のソースは読んでいない。ffmpeg は、素材を
  作ることと、取り出したフレームがデコードできるかを確かめることだけに使う。
- WAV に入った DTS と Dolby Digital（M6.1073、`coded_words`）: ATSC A/52A（2001-08-20。ATSC のサイトで無料で公開されている）の付属書 B
  （IEC 60958 で送るときの区切り: 見出しの語 Pa 0xF872、Pb 0x4E1F、Pc の中身の種類、Pd の長さ（ビット）、次の区切りまでの 0）。
  IEC 61937 は有料なので見ていない。DTS の区切りも同じ見出しで始まり、そのあとの同期語（ETSI TS 102 114 の 5.3）で見分ける。
  14 ビットの並びは、公開されている 16 ビットの並びを、1 語の下の 14 ビットに順に入れたもの（同期語 0x1FFF 0xE800）。
  ffmpeg は、素材（`-f spdif`、`dca_core`）を作ることと、取り出したフレームがデコードできるかを確かめることだけに使う。
- Flash ビデオ（M6.1074、`flv` と `flv_mp4`）: 「Adobe Flash Video File Format Specification」Version 10.1（2010-08）の付属書 E
  （E.2 の見出し、E.4.1 のタグ、E.4.2 の音、E.4.3 の映像、AVCPacketType と CompositionTime）。Adobe が公開したもので、文書の表示は
  Creative Commons の表示・非営利 3.0（文書を写すときの条件。形式を読むプログラムへの条件はない）。文と図は写していない。2023 年からの拡張
  （M6.1404）は、Veovera Software Organization の「Enhanced RTMP」v2（文書の版 v2-2026-11-22-r2、Apache-2.0。文は写していない）の
  「Enhanced Audio」と「Enhanced Video」: 拡張の見出し（4 文字のコーデック、パケットの種類、その前の ModEx の合図、マルチトラックの
  トラックとその長さ）と、HEVC、AV1、VP9、AAC、MP3、Opus、AC-3、E-AC-3、FLAC の各パケットの中身。トラックがいくつもあるときは、
  種類ごとに最初に始まるトラックを読む。ModEx のナノ秒の時刻は使わない（ミリ秒の時刻をフレームレートに戻すので）。VP8 と VVC、
  AC-4 と MPEG-H 3D Audio は読まずに名前を言う。
  作る MP4 の表は ISO/IEC 14496-12（ISO のサイトで無料）の箱で、`esds` と `avcC` と `hvcC` の中は 14496-1 と 14496-15（8.3.3.1）の形。
  M6.1404 の `flv_codings` が作るサンプルエントリーとピクチャーの大きさ、音のフレームの長さは: HEVC は ITU-T H.265 の 7.3.2.2.1
  （`programmes` と同じ）、AV1 は AOMedia の「AV1 Bitstream & Decoding Process Specification」1.0.0 Errata 1（2019-01-08）の
  5.3 と 5.5 と「AV1 Codec ISO Media File Format Binding」1.2.0（2019-12-12）の 2.3（`av1C`）、VP9 は WebM プロジェクトの
  「VP9 Bitstream & Decoding Process Specification」0.6（2016-03-31）の 6.2 と「VP Codec ISO Media File Format Binding」1.0
  （`vpcC`）、Opus は RFC 6716 の 3.1、RFC 7845 の 5.1（`OpusHead`）と「Encapsulation of Opus in ISO Base Media File Format」
  0.6.8（2016-04-28）の 4.3（`dOps`）、AC-3 と E-AC-3 は ETSI TS 102 366 V1.4.1（2017-09）の 4.4.1、4.4.2、表 4.13、E.1.2、
  F.4（`dac3`）、F.6（`dec3`）、FLAC は RFC 9639（2024-12）の 8.1、8.2、9.1 と Xiph.Org の「Encapsulation of FLAC in ISO Base
  Media File Format」0.0.4 の 3.3.2（`dfLa`）。
  他の実装のソースは読んでいない（veovera のリポジトリにある実装も）。ffmpeg は、同じストリームの FLV と MP4 を作って比べることだけに使う。
  ffmpeg の書かない形（ModEx、マルチトラック、CodedFramesX、コマンド、4 文字の名前の H.264・AAC・MP3、見出しのない Opus）は、
  テストで ffmpeg の FLV のタグを仕様の表のとおりに書き直して作る。
- DVB 字幕（M6.1125、`dvb_subtitles`。どのストリームかは `ts_subtitles`）: DVB Document A009（2017-11。ETSI EN 300 743 V1.6.1 と同じ文。
  DVB のサイトで無料）の 5.1（エポックと表示セット、ページの時間切れ、言わないときの画面の大きさ）、7.1（PES パケット）、7.2（表示の定義、ページ、領域、
  色の表、オブジェクトの各セグメント。画素の符号は 7.2.5.2、ビットマップは 7.2.5.3）、10（送られる前の色）。ビットマップの行のフィルターは
  W3C の PNG の勧告。ETSI EN 300 468 V1.16.1 の 6.2.41（字幕の記述子 0x59）。他の実装のソースは
  読んでいない。ffmpeg は、字幕の入った録画を作ることと、同じ録画を映した絵を比べることだけに使う。
- ARIB 字幕（M6.1126、`arib_captions` と `arib_symbols`）: ARIB STD-B24 V6.4-E1 の第 1 編第 2 部 7.1（8 単位符号: 符号の組と指示・呼び出し、制御符号、
  既定のマクロ、Table 7-10 / 7-11 と 7-19 の追加記号と追加漢字）と 8（何がいつ初期化されるか）、第 3 部 9（データグループの Table 9-1 と 9-2、字幕管理
  データ、字幕文データ、データユニット、9.6.1 のデータ符号化方式 0x0008）、V6.2-E1 の第 3 編 5.1（Table 5-1: パケットの中で前に付く見出し）。
  ARIB STD-B10 V4.6-E1 の Table 6-32（データ符号化方式記述子 0xFD）。ARIB TR-B14 V6.7-E1 の第 3 編 4（運用: 表示の大きさ、Table 4-13 と 4-15 の既定の
  値、3 分で初期化）。どれも ARIB のサイトで無料で公開されている（英語版）。JIS X 0208 の文字は `encoding_rs`（EUC-JP。区点は同じ）、それ以外の
  記号と漢字の表は STD-B24 の表の Unicode の欄から自分で作った。南アメリカの放送のラテン文字の組は、公開されている録画のバイト列から
  （その規格 ABNT NBR 15606-1 は無料でなく、読んでいない）。libaribcaption、aribb24 ほか、他の実装のソースは読んでいない。ffmpeg のデコーダー
  （`libaribcaption`、`libaribb24`）は、同じ録画を読ませて文字を比べることだけに使う。
- 文字放送の字幕（M6.1127、`teletext`）: ETSI EN 300 706 V1.2.1（2003-04）の 7（パケットとページ）、8（誤り訂正）、9.3 と 9.4（ページの見出しとその制御ビット、行、
  X/26、X/28、M/29）、12.2（行の中の制御符号。M6.1522: Table 26 の色の符号 0/0〜0/7 と 1/0〜1/7、行の始めの白）、12.3（X/26 の文字）、
  12.4（M6.1522: Table 30 の CLUT 0 の色）、15（言語と文字の組。Table 32、33、35〜43）。ETSI EN 300 472 V1.4.1 の 4
  （PES パケットとデータユニット）と付属書 A（時刻のないパケット）。時刻のない文字放送には、番組の時計（ITU-T H.222.0 の 2.4.3.5）を使う。ETSI EN 300 468 V1.16.1 の 6.2.43（文字放送の記述子 0x56、Table 101 と 102: 字幕のページの種類 0x02 と 0x05）。
  どれも ETSI のサイトで無料。libzvbi ほか、他の実装のソースは読んでいない。ffmpeg のデコーダー（`libzvbi_teletextdec`）は、同じ録画を
  読ませて文字を比べることだけに使う。
- MKV の中の DVB 字幕と ARIB 字幕（M6.1129、`S_DVBSUB` と `S_ARIBSUB`）: どう入っているかは matroska.org の「Subtitles」（CodecPrivate に 2 つの
  ページの番号。ブロックは PES パケットの中身）。
- ビデオの中の、取り出せない字幕の名前（M6.1041、`unusable_subtitles`）: Matroska の CodecID は matroska.org。
- 番組がいくつもあるトランスポートストリーム（M6.1151、`programmes`）: ITU-T H.222.0 v9（下と同じもの）の 2.4.4.3（番組の表 PAT）と 2.4.4.8
  （番組のストリームの表 PMT）、付属書 A（CRC）。絵の大きさは、ITU-T H.262 の 6.2.2.1、H.264（08/2021）の 7.3.2.1.1、
  H.265（08/2021）の 7.3.2.2.1 と 7.3.3（どれも ITU のサイトで無料）。
- 索引を作る読みのあいだに見る、絵の種類の変わり目（M6.1410、`kinds_seen`）: ITU-T H.222.0 v9 の 2.4.3.2（トランスポートパケット、
  transport_error_indicator と transport_scrambling_control）、2.4.3.6 / 2.4.3.7（PES パケットと PTS）、2.5.3.3（パック）、2.14.1
  （AVC のアクセスユニットはデリミターで始まる）。ISO/IEC 11172-1 の 2.4.3.2 / 2.4.3.3（MPEG-1 システムのパックとパケット）。
  ITU-T H.262 の 6.2.2.1（シーケンスヘッダー）と H.264（08/2021）の 7.3.1（NAL ユニットの見出し）、7.3.2.1.1。読み方は craft-media の
  `mpegts` の read_at を外から記録して見た（中は読んでいない）。他の実装のソースは読んでいない。
- 途中で音だけが別の PID に移る録画（M6.1449、`moved_sound`）: ITU-T H.222.0 v9（08/2023。下と同じもの）の 2.4.3.2（payload_unit_start_indicator）、
  2.4.4.2（pointer_field）、2.4.4.8（PMT の program_number、version_number、current_next_indicator、ストリームの並び）。
  前の音が消え、次の音が同じ番組の別の版の表に現れ、どちらも載る表がなく、映像の PID が両方の表にあることを確かめる。
  新しく使った資料はこれだけで、他の実装のソースは読んでいない。
- HDR の映画のストリームが言う明るさ（M6.1513、`stream_light`）: ITU-T H.265（08/2021）の 7.3.1.1 と 7.4.2（NAL ユニットと
  emulation_prevention_three_byte）、7.3.2.4（SEI の RBSP）、7.3.5（SEI のメッセージの種類と大きさ）、D.2.28（mastering display colour
  volume、payloadType 137）、D.2.35（content light level information、144）。H.264（08/2021）は 7.3.1、7.3.2.3、7.3.2.3.1 と付属書 D
  （同じ 137 と 144）。MP4 と MOV のサンプルと `avcC`、`hvcC` の並びは ISO/IEC 14496-15 の 5.3.3.1 と 8.3.3.1（長さの付いた NAL ユニット）、
  トランスポートストリームは ITU-T H.222.0 v9 の 2.4.3.2、2.4.3.6、表 2-34（stream_type 0x1B と 0x24）、Matroska は craft-media の公開 API で
  最初のブロックを読む。決まり（MaxCLL があればそれを、マスタリングディスプレイより明るくなく、なければディスプレイの明るさ）は M6.1123 の
  入れ物のと同じ（FilmCraft の `HdrMetadata::peak_nits`）。他の実装のソースは読んでいない。ffmpeg は SEI の入った映画を作ることと、
  読んだものを比べることだけに使う。
- インターレースの HDR の映画のフィールドの色（M6.1513、`colour_table` の `rgba_of_fields`）: ITU-T H.262 の 6.1.1.8（インターレースの
  フレームの 4:2:0 の色差の行は、どちらかのフィールドのもの）。
- DVD の 24 ビットの LPCM の並び（M6.1124、`ts_audio`）: 米国特許 5,892,848（2 サンプル分の上の 16 ビット S2n、S2n+1 のあとに、下の 8 ビット e2n、e2n+1）。
- Dolby TrueHD の中の Dolby Digital（M6.736、`bd_ac3`）:
  - ITU-T H.222.0 v9（08/2023。ITU のサイトで無料で公開されている）: 2.4.3.6 / 2.4.3.7（PES パケットの構文 Table 2-21、
    stream_id の割り当て Table 2-22 の extended_stream_id 0xFD、stream_id_extension の割り当て Table 2-27）。
    Blu-ray が TrueHD と AC-3 のパケットに付ける stream_id_extension の値は公開されていないので、使わない（見分けるのは
    中身だけ）。トランスポートストリームを読むのは craft-media の `mpegts`（公開 API だけ。0xFD のパケットもその PID の
    単位として返すことは、手で書いたストリームのテスト `tests/all/bd_truehd.rs` で確かめた）。
  - ETSI TS 102 366 V1.4.1（2017-09。ETSI のサイトで無料で公開されている）: 4.1（同期フレームは 1,536 サンプル）、
    4.3.1 / 4.4.1（syncinfo: 同期語 0x0B77、crc1、fscod の Table 4.1、frmsizecod）、Table 4.13（フレームの大きさ）、
    4.4.2.1（bsid は 8 以下が AC-3）、E.1.3.1.6（E-AC-3 の bsid は 16）、6.10.1（CRC の確かめ方: x^16 + x^15 + x^2 + 1、
    同期語を除いて、最初の 5/8 のあとと全体のあとでレジスターが 0）。
  - 他の実装（ffmpeg、libbluray、tsMuxeR など）のソースは読んでいない。ffmpeg は、取り出した `.ac3` が厳しい誤りの
    検出でデコードできるか、E-AC-3 のフレームを作るためだけに使う（外部オラクル、AGENTS.md ルール 9）。
- フレームの並べ方（タイムラインの頭から、プレイアイテムのつなぎ、同じフレームを 2 回入れない）は 2 つで共通（`bd_audio`）。
- M2TS / TS のファイルの Dolby TrueHD と一緒に入っている Dolby Digital（M6.1072、`true_hd_ac3`）: 見分け方は `bd_ac3` と同じ（同期フレームの CRC）。
  新しく使った資料はない。
