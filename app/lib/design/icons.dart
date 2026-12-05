// Burumy icons: the ONE place that says which picture every icon uses.
//
// Eric 2026-12-04: Phosphor Icons 2.1 (MIT, phosphoricons.com) replace the
// old iPhone CupertinoIcons everywhere.
//   * Line icons = Phosphor Regular.
//   * Selected / switched-on marks (picked check, selected tab, play/pause,
//     verified seal, chat timer on, clear/remove badges) = Phosphor Fill.
// Same thing = same icon on every screen: screens use only `Ic.xxx`, never a
// font class directly. Sizes stay in tokens.dart.
//
// Fonts: assets/fonts/Phosphor-Regular.ttf + Phosphor-Fill.ttf (pubspec
// families PhosphorRegular / PhosphorFill). Every Phosphor weight uses the
// same code points, so to change the weight of EVERY line icon later
// (Light / Bold after the design direction is picked) put that weight's .ttf
// in pubspec and change only [_line] below.
// Not allowed here: SF Symbols (Apple licence) and Telegram icons.
// Each entry: Phosphor name, then the old CupertinoIcons name(s) it replaced.

import 'package:flutter/widgets.dart';

/// Font of every line icon (one line to change the weight).
const _line = 'PhosphorRegular';

/// Font of selected / on marks.
const _solid = 'PhosphorFill';

abstract final class Ic {
  // ---- line icons ----
  static const airplane = IconData(0xe002, fontFamily: _line); // airplane · airplane
  static const alarm = IconData(0xe006, fontFamily: _line); // alarm · alarm
  static const archive = IconData(0xe00c, fontFamily: _line); // archive · archivebox, archivebox_fill
  static const arrowDown = IconData(0xe03e, fontFamily: _line); // arrowDown · arrow_down
  static const arrowDownLeft = IconData(0xe040, fontFamily: _line); // arrowDownLeft · arrow_down_left
  static const arrowRight = IconData(0xe06c, fontFamily: _line); // arrowRight · arrow_right
  static const arrowUp = IconData(0xe08e, fontFamily: _line); // arrowUp · arrow_up
  static const arrowUpRight = IconData(0xe092, fontFamily: _line); // arrowUpRight · arrow_up_right
  static const at = IconData(0xe0ac, fontFamily: _line); // at · at
  static const back = IconData(0xe138, fontFamily: _line); // caretLeft · chevron_back
  static const bag = IconData(0xe0b0, fontFamily: _line); // bag · bag_fill
  static const batteryFull = IconData(0xe0c0, fontFamily: _line); // batteryFull · battery_100
  static const batteryLow = IconData(0xe0c4, fontFamily: _line); // batteryLow · battery_25
  static const bell = IconData(0xe0ce, fontFamily: _line); // bell · bell, bell_fill
  static const bellOff = IconData(0xe0d4, fontFamily: _line); // bellSlash · bell_slash, bell_slash_fill
  static const block = IconData(0xe3de, fontFamily: _line); // prohibit · nosign
  static const book = IconData(0xe0e2, fontFamily: _line); // book · book, book_fill
  static const bookmark = IconData(0xe0ea, fontFamily: _line); // bookmarkSimple · bookmark, bookmark_fill
  static const broadcast = IconData(0xe0f2, fontFamily: _line); // broadcast · antenna_radiowaves_left_right
  static const brush = IconData(0xe6f0, fontFamily: _line); // paintBrush · paintbrush, paintbrush_fill
  static const bubble = IconData(0xe192, fontFamily: _line); // circlesThree · circle_grid_hex_fill
  static const bug = IconData(0xe5f4, fontFamily: _line); // bug · ant_fill
  static const calendar = IconData(0xe10a, fontFamily: _line); // calendarBlank · calendar
  static const calendarPlus = IconData(0xe714, fontFamily: _line); // calendarPlus · calendar_badge_plus
  static const camera = IconData(0xe10e, fontFamily: _line); // camera · camera, camera_fill
  static const cameraRotate = IconData(0xe7a4, fontFamily: _line); // cameraRotate · camera_rotate_fill
  static const car = IconData(0xe112, fontFamily: _line); // car · car, car_fill
  static const cards = IconData(0xe0f8, fontFamily: _line); // cards · square_stack, rectangle_stack
  static const caretDown = IconData(0xe136, fontFamily: _line); // caretDown · chevron_down
  static const caretLeft = IconData(0xe138, fontFamily: _line); // caretLeft · chevron_left
  static const caretRight = IconData(0xe13a, fontFamily: _line); // caretRight · chevron_right, right_chevron, chevron_forward
  static const caretUp = IconData(0xe13c, fontFamily: _line); // caretUp · chevron_up
  static const caretUpDown = IconData(0xe140, fontFamily: _line); // caretUpDown · chevron_up_chevron_down
  static const cart = IconData(0xe41e, fontFamily: _line); // shoppingCart · cart, cart_fill
  static const chartBar = IconData(0xe150, fontFamily: _line); // chartBar · chart_bar_alt_fill, chart_bar_fill
  static const chartPie = IconData(0xe158, fontFamily: _line); // chartPie · chart_pie_fill
  static const chat = IconData(0xe168, fontFamily: _line); // chatCircle · chat_bubble, chat_bubble_fill
  static const chatText = IconData(0xe17a, fontFamily: _line); // chatText · chat_bubble_text, chat_bubble_text_fill, text_bubble, text_bubble_fill
  static const chats = IconData(0xe17e, fontFamily: _line); // chatsCircle · chat_bubble_2
  static const check = IconData(0xe182, fontFamily: _line); // check · checkmark_alt, check_mark, checkmark
  static const checkCircle = IconData(0xe184, fontFamily: _line); // checkCircle · checkmark_circle, checkmark_alt_circle
  static const circle = IconData(0xe18a, fontFamily: _line); // circle · circle
  static const clipboard = IconData(0xe198, fontFamily: _line); // clipboardText · doc_on_clipboard_fill
  static const clock = IconData(0xe19a, fontFamily: _line); // clock · clock, clock_fill
  static const close = IconData(0xe4f6, fontFamily: _line); // x · xmark
  static const cloud = IconData(0xe1aa, fontFamily: _line); // cloud · cloud, cloud_fill
  static const cloudFog = IconData(0xe53c, fontFamily: _line); // cloudFog · cloud_fog
  static const cloudSun = IconData(0xe540, fontFamily: _line); // cloudSun · cloud_sun_fill
  static const cloudUpload = IconData(0xe1ae, fontFamily: _line); // cloudArrowUp · cloud_upload_fill
  static const code = IconData(0xe1bc, fontFamily: _line); // code · chevron_left_slash_chevron_right
  static const columns = IconData(0xe546, fontFamily: _line); // columns · rectangle_split_3x1
  static const compass = IconData(0xe1c8, fontFamily: _line); // compass · compass, compass_fill
  static const compose = IconData(0xe34c, fontFamily: _line); // notePencil · square_pencil
  static const contacts = IconData(0xe4c4, fontFamily: _line); // userCircle · person_crop_circle
  static const contrast = IconData(0xe18c, fontFamily: _line); // circleHalf · circle_lefthalf_fill, circle_righthalf_fill
  static const copy = IconData(0xe1ca, fontFamily: _line); // copy · doc_on_doc, doc_on_doc_fill
  static const copySimple = IconData(0xe1cc, fontFamily: _line); // copySimple · square_on_square, rectangle_on_rectangle
  static const crop = IconData(0xe1d4, fontFamily: _line); // crop · crop_rotate
  static const cube = IconData(0xe1da, fontFamily: _line); // cube · cube, cube_fill
  static const desktop = IconData(0xe560, fontFamily: _line); // desktop · desktopcomputer
  static const download = IconData(0xe028, fontFamily: _line); // arrowCircleDown · arrow_down_circle_fill, arrow_down_circle
  static const draw = IconData(0xec92, fontFamily: _line); // handSwipeRight · hand_draw, hand_draw_fill
  static const drop = IconData(0xe210, fontFamily: _line); // drop · drop, drop_fill
  static const enter = IconData(0xe044, fontFamily: _line); // arrowElbowDownLeft · return_icon
  static const expand = IconData(0xe0a2, fontFamily: _line); // arrowsOut · arrow_up_left_arrow_down_right
  static const eye = IconData(0xe220, fontFamily: _line); // eye · eye
  static const eyeglasses = IconData(0xe7ba, fontFamily: _line); // eyeglasses · 큰 글씨 모드
  static const eyeSlash = IconData(0xe224, fontFamily: _line); // eyeSlash · eye_slash, eye_slash_fill
  static const eyedropper = IconData(0xe568, fontFamily: _line); // eyedropper · eyedropper
  static const fast = IconData(0xeac2, fontFamily: _line); // rabbit · hare_fill
  static const file = IconData(0xe230, fontFamily: _line); // file · doc, doc_fill
  static const fileText = IconData(0xe23a, fontFamily: _line); // fileText · doc_text, doc_text_fill
  static const filmStrip = IconData(0xe792, fontFamily: _line); // filmStrip · play_rectangle_fill
  static const filter = IconData(0xe268, fontFamily: _line); // funnelSimple · line_horizontal_3_decrease
  static const filters = IconData(0xe194, fontFamily: _line); // circlesThreePlus · circle_grid_hex
  static const flag = IconData(0xe244, fontFamily: _line); // flag · flag_fill
  static const flame = IconData(0xe624, fontFamily: _line); // flame · flame, flame_fill
  static const flash = IconData(0xe2de, fontFamily: _line); // lightning · bolt_fill
  static const flashAuto = IconData(0xea84, fontFamily: _line); // lightningA · bolt_badge_a
  static const flashOff = IconData(0xe2e0, fontFamily: _line); // lightningSlash · bolt_slash, bolt_slash_fill
  static const flower = IconData(0xe75e, fontFamily: _line); // flower · tortoise_fill
  static const folder = IconData(0xe24a, fontFamily: _line); // folder · folder, folder_fill
  static const channel = IconData(0xe324, fontFamily: _line); // megaphone · channels (folder tabs, side menu)
  static const bot = IconData(0xe762, fontFamily: _line); // robot · bots (folder tabs, side menu)
  static const folderAdd = IconData(0xe258, fontFamily: _line); // folderPlus · folder_badge_plus
  static const folderUser = IconData(0xeb46, fontFamily: _line); // folderUser · folder_fill_badge_person_crop
  static const forward = IconData(0xe026, fontFamily: _line); // arrowBendUpRight · arrowshape_turn_up_right, arrowshape_turn_up_right_fill
  static const function = IconData(0xe31e, fontFamily: _line); // mathOperations · function
  static const game = IconData(0xe26e, fontFamily: _line); // gameController · gamecontroller_fill
  static const gift = IconData(0xe276, fontFamily: _line); // gift · gift, gift_fill
  static const globe = IconData(0xe288, fontFamily: _line); // globe · globe
  static const grid = IconData(0xe464, fontFamily: _line); // squaresFour · square_grid_2x2, square_grid_2x2_fill
  static const group = IconData(0xe68e, fontFamily: _line); // usersThree · person_3_fill, person_3
  static const guide = IconData(0xe2f4, fontFamily: _line); // listDashes · square_list, square_list_fill
  static const hand = IconData(0xe57e, fontFamily: _line); // handPalm · hand_raised_fill, hand_raised
  static const hangUp = IconData(0xe3bc, fontFamily: _line); // phoneDisconnect · phone_down_fill
  static const hash = IconData(0xe2a2, fontFamily: _line); // hash · number
  static const headphones = IconData(0xe2a6, fontFamily: _line); // headphones · headphones
  static const heart = IconData(0xe2a8, fontFamily: _line); // heart · heart, heart_fill, suit_heart_fill
  static const heartCircle = IconData(0xe2a8, fontFamily: _line); // heart · heart_circle, heart_circle_fill
  static const help = IconData(0xe3e8, fontFamily: _line); // question · question_circle, question_circle_fill
  static const hourglass = IconData(0xe2b2, fontFamily: _line); // hourglass · hourglass
  static const image = IconData(0xe2ca, fontFamily: _line); // image · photo, photo_fill
  static const images = IconData(0xe836, fontFamily: _line); // images · photo_on_rectangle, photo_fill_on_rectangle_fill
  static const info = IconData(0xe2ce, fontFamily: _line); // info · info_circle_fill
  static const keyboard = IconData(0xe2d8, fontFamily: _line); // keyboard · keyboard
  static const laptop = IconData(0xe586, fontFamily: _line); // laptop · device_laptop
  static const leaf = IconData(0xe2da, fontFamily: _line); // leaf · leaf_arrow_circlepath
  static const lightbulb = IconData(0xe2dc, fontFamily: _line); // lightbulb · lightbulb, lightbulb_fill
  static const link = IconData(0xe2e2, fontFamily: _line); // link · link, link_circle_fill
  static const list = IconData(0xe2f2, fontFamily: _line); // listBullets · list_bullet
  static const location = IconData(0xe316, fontFamily: _line); // mapPin · location_solid, location_fill, location_circle_fill
  static const lock = IconData(0xe2fa, fontFamily: _line); // lock · lock_fill, lock
  static const lockOpen = IconData(0xe306, fontFamily: _line); // lockOpen · lock_open_fill
  static const magicWand = IconData(0xe6b6, fontFamily: _line); // magicWand · wand_stars
  static const mail = IconData(0xe214, fontFamily: _line); // envelope · envelope
  static const mailOpen = IconData(0xe216, fontFamily: _line); // envelopeOpen · envelope_open
  static const map = IconData(0xe31a, fontFamily: _line); // mapTrifold · map_fill
  static const menu = IconData(0xe2f0, fontFamily: _line); // list · line_horizontal_3
  static const mic = IconData(0xe326, fontFamily: _line); // microphone · mic_fill, mic
  static const micOff = IconData(0xe328, fontFamily: _line); // microphoneSlash · mic_slash_fill, mic_slash
  static const minus = IconData(0xe32a, fontFamily: _line); // minus · minus
  static const minusCircle = IconData(0xe32c, fontFamily: _line); // minusCircle · minus_circle
  static const moon = IconData(0xe330, fontFamily: _line); // moon · moon_fill
  static const moonStars = IconData(0xe58e, fontFamily: _line); // moonStars · moon_stars_fill
  static const more = IconData(0xe1fe, fontFamily: _line); // dotsThree · ellipsis
  static const move = IconData(0xe0a4, fontFamily: _line); // arrowsOutCardinal · move
  static const music = IconData(0xe340, fontFamily: _line); // musicNotes · music_note_2
  static const musicNote = IconData(0xe33c, fontFamily: _line); // musicNote · music_note
  static const news = IconData(0xe344, fontFamily: _line); // newspaper · news_solid
  static const openOut = IconData(0xe5de, fontFamily: _line); // arrowSquareOut · square_arrow_right
  static const package = IconData(0xe390, fontFamily: _line); // package · cube_box_fill
  static const paperclip = IconData(0xe39a, fontFamily: _line); // paperclip · paperclip
  static const paw = IconData(0xe648, fontFamily: _line); // pawPrint · paw, paw_solid
  static const pencil = IconData(0xe3b4, fontFamily: _line); // pencilSimple · pencil
  static const pencilLine = IconData(0xebc6, fontFamily: _line); // pencilSimpleLine · pencil_outline
  static const people = IconData(0xe4d6, fontFamily: _line); // users · person_2_fill, person_2
  static const person = IconData(0xe4c2, fontFamily: _line); // user · person_fill, person
  static const personAdd = IconData(0xe4ca, fontFamily: _line); // userCirclePlus · person_crop_circle_badge_plus
  static const personCheck = IconData(0xec38, fontFamily: _line); // userCircleCheck · person_crop_circle_badge_checkmark
  static const personRemove = IconData(0xe4c8, fontFamily: _line); // userCircleMinus · person_crop_circle_badge_xmark
  static const personWarning = IconData(0xe6fc, fontFamily: _line); // userFocus · person_crop_circle_badge_exclam
  static const phone = IconData(0xe3b8, fontFamily: _line); // phone · phone
  static const phonePlus = IconData(0xec56, fontFamily: _line); // phonePlus · phone_badge_plus
  static const phonePortrait = IconData(0xe1e0, fontFamily: _line); // deviceMobile · device_phone_portrait
  static const pin = IconData(0xe3e2, fontFamily: _line); // pushPin · pin, pin_fill
  static const playCircleLine = IconData(0xe3d2, fontFamily: _line); // playCircle · play_circle
  static const plus = IconData(0xe3d4, fontFamily: _line); // plus · add, plus
  static const plusCircle = IconData(0xe3d6, fontFamily: _line); // plusCircle · add_circled_solid, plus_circle_fill, add_circled
  static const plusMinus = IconData(0xe3d8, fontFamily: _line); // plusMinus · plusminus_circle
  static const pointing = IconData(0xe29a, fontFamily: _line); // handPointing · hand_point_right_fill
  static const privacy = IconData(0xe40e, fontFamily: _line); // shieldChevron · shield_lefthalf_fill
  static const qrCode = IconData(0xe3e6, fontFamily: _line); // qrCode · qrcode
  static const quote = IconData(0xe660, fontFamily: _line); // quotes · quote_bubble, text_quote
  static const record = IconData(0xe3ee, fontFamily: _line); // record · smallcircle_circle
  static const redo = IconData(0xe08c, fontFamily: _line); // arrowUUpRight · arrow_uturn_right
  static const refresh = IconData(0xe094, fontFamily: _line); // arrowsClockwise · arrow_2_circlepath
  static const repeat = IconData(0xe3f6, fontFamily: _line); // repeat · repeat
  static const repeatOnce = IconData(0xe3f8, fontFamily: _line); // repeatOnce · repeat_1
  static const reply = IconData(0xe024, fontFamily: _line); // arrowBendUpLeft · arrowshape_turn_up_left, arrowshape_turn_up_left_fill, reply
  static const report = IconData(0xe16c, fontFamily: _line); // chatCircleDots · exclamationmark_bubble, exclamationmark_bubble_fill
  static const requests = IconData(0xe180, fontFamily: _line); // chatsTeardrop · bubble_left_bubble_right_fill
  static const rocket = IconData(0xe3fc, fontFamily: _line); // rocket · rocket_fill
  static const rotateLeft = IconData(0xe038, fontFamily: _line); // arrowCounterClockwise · arrow_counterclockwise, rotate_left
  static const rotateRight = IconData(0xe036, fontFamily: _line); // arrowClockwise · arrow_clockwise, arrow_clockwise_circle_fill
  static const rows = IconData(0xe5a2, fontFamily: _line); // rows · square_split_1x2
  static const saveDown = IconData(0xe010, fontFamily: _line); // trayArrowDown · tray_arrow_down_fill, square_arrow_down
  static const scan = IconData(0xebb6, fontFamily: _line); // scan · qrcode_viewfinder
  static const scanText = IconData(0xebb6, fontFamily: _line); // scan · doc_text_viewfinder
  static const scissors = IconData(0xeae0, fontFamily: _line); // scissors · scissors
  static const screenshot = IconData(0xe69a, fontFamily: _line); // selection · camera_viewfinder
  static const scribble = IconData(0xe662, fontFamily: _line); // scribbleLoop · scribble
  static const search = IconData(0xe30c, fontFamily: _line); // magnifyingGlass · search
  static const security = IconData(0xe708, fontFamily: _line); // shieldCheckered · lock_shield_fill, lock_shield
  static const send = IconData(0xe398, fontFamily: _line); // paperPlaneTilt · paperplane, paperplane_fill
  static const settings = IconData(0xe270, fontFamily: _line); // gear · gear, gear_alt, gear_alt_fill
  static const share = IconData(0xeaf0, fontFamily: _line); // export · square_arrow_up
  static const shield = IconData(0xe40a, fontFamily: _line); // shield · shield, shield_fill
  static const shieldCheck = IconData(0xe40c, fontFamily: _line); // shieldCheck · checkmark_shield, checkmark_shield_fill
  static const shieldWarning = IconData(0xe412, fontFamily: _line); // shieldWarning · exclamationmark_shield, exclamationmark_shield_fill
  static const shrink = IconData(0xe09a, fontFamily: _line); // arrowsIn · arrow_down_right_arrow_up_left
  static const sidebar = IconData(0xeab6, fontFamily: _line); // sidebar · sidebar_left
  static const skipBack = IconData(0xe1a0, fontFamily: _line); // clockCounterClockwise · gobackward_10
  static const skipForward = IconData(0xe19e, fontFamily: _line); // clockClockwise · goforward_10
  static const sleep = IconData(0xe58e, fontFamily: _line); // moonStars · moon_zzz, moon_zzz_fill
  static const sliders = IconData(0xe434, fontFamily: _line); // slidersHorizontal · slider_horizontal_3
  static const smiley = IconData(0xe436, fontFamily: _line); // smiley · smiley, smiley_fill
  static const snow = IconData(0xe5aa, fontFamily: _line); // snowflake · snow
  static const sort = IconData(0xe098, fontFamily: _line); // arrowsDownUp · arrow_up_arrow_down
  static const sparkle = IconData(0xe6a2, fontFamily: _line); // sparkle · sparkles
  static const speaker = IconData(0xe44a, fontFamily: _line); // speakerHigh · speaker_2_fill, speaker_2, speaker_3_fill
  static const speakerOff = IconData(0xe45a, fontFamily: _line); // speakerSlash · speaker_slash_fill
  static const spellCheck = IconData(0xe5c4, fontFamily: _line); // textUnderline · textformat_abc_dottedunderline
  static const sport = IconData(0xe724, fontFamily: _line); // basketball · sportscourt, sportscourt_fill
  static const square = IconData(0xe45e, fontFamily: _line); // square · square
  static const stack = IconData(0xe466, fontFamily: _line); // stack · square_stack_3d_up, square_stack_3d_up_fill
  static const star = IconData(0xe46a, fontFamily: _line); // star · star_fill
  static const sticker = IconData(0xe5ac, fontFamily: _line); // sticker · text_badge_star
  static const stopCircle = IconData(0xe46e, fontFamily: _line); // stopCircle · stop_circle
  static const sun = IconData(0xe472, fontFamily: _line); // sun · sun_max, sun_max_fill
  static const swap = IconData(0xe0a0, fontFamily: _line); // arrowsLeftRight · arrow_right_arrow_left, arrow_left_right
  static const table = IconData(0xe476, fontFamily: _line); // table · table
  static const tag = IconData(0xe478, fontFamily: _line); // tag · tag
  static const textAa = IconData(0xe6ee, fontFamily: _line); // textAa · textformat
  static const textAbc = IconData(0xe6ee, fontFamily: _line); // textAa · textformat_abc
  static const textAlignLeft = IconData(0xe484, fontFamily: _line); // textAlignLeft · text_alignleft
  static const textField = IconData(0xeb0a, fontFamily: _line); // textbox · pencil_ellipsis_rectangle
  static const textSize = IconData(0xe48a, fontFamily: _line); // textT · textformat_size
  static const thermometer = IconData(0xe5c6, fontFamily: _line); // thermometer · thermometer
  static const thumbsDown = IconData(0xe48c, fontFamily: _line); // thumbsDown · hand_thumbsdown
  static const thumbsUp = IconData(0xe48e, fontFamily: _line); // thumbsUp · hand_thumbsup
  static const timer = IconData(0xe492, fontFamily: _line); // timer · timer
  static const toBottom = IconData(0xe05c, fontFamily: _line); // arrowLineDown · arrow_down_to_line
  static const toTop = IconData(0xe066, fontFamily: _line); // arrowLineUp · arrow_up_to_line
  static const trash = IconData(0xe4a6, fontFamily: _line); // trash · trash, trash_fill
  static const tree = IconData(0xe6da, fontFamily: _line); // tree · tree
  static const turnDownRight = IconData(0xe046, fontFamily: _line); // arrowElbowDownRight · arrow_turn_down_right
  static const undo = IconData(0xe08a, fontFamily: _line); // arrowUUpLeft · arrow_uturn_left
  static const unpin = IconData(0xe3e4, fontFamily: _line); // pushPinSlash · pin_slash, pin_slash_fill
  static const unread = IconData(0xe218, fontFamily: _line); // envelopeSimple · envelope_badge, envelope_badge_fill
  static const upload = IconData(0xe030, fontFamily: _line); // arrowCircleUp · arrow_up_circle_fill
  static const userMinus = IconData(0xe4ce, fontFamily: _line); // userMinus · person_badge_minus, person_badge_minus_fill
  static const userPlus = IconData(0xe4d0, fontFamily: _line); // userPlus · person_badge_plus
  static const userSquare = IconData(0xe4d4, fontFamily: _line); // userSquare · person_crop_square
  static const vibrance = IconData(0xe566, fontFamily: _line); // dropHalf · drop_triangle
  static const video = IconData(0xe4da, fontFamily: _line); // videoCamera · videocam, videocam_fill, video_camera, video_camera_solid
  static const videoNote = IconData(0xe4da, fontFamily: _line); // videoCamera · videocam_circle_fill
  static const warning = IconData(0xe4e0, fontFamily: _line); // warning · exclamationmark_triangle_fill
  static const warningCircle = IconData(0xe4e2, fontFamily: _line); // warningCircle · exclamationmark_circle, exclamationmark_circle_fill
  static const warningOctagon = IconData(0xe4e4, fontFamily: _line); // warningOctagon · exclamationmark_octagon_fill
  static const waveform = IconData(0xe802, fontFamily: _line); // waveform · waveform
  static const wifi = IconData(0xe4ea, fontFamily: _line); // wifiHigh · wifi
  static const window = IconData(0xe5da, fontFamily: _line); // appWindow · macwindow
  static const wrench = IconData(0xe5d4, fontFamily: _line); // wrench · wrench_fill
  static const xCircle = IconData(0xe4f8, fontFamily: _line); // xCircle · xmark_circle
  static const zoomIn = IconData(0xe310, fontFamily: _line); // magnifyingGlassPlus · zoom_in
  static const zoomOut = IconData(0xe30e, fontFamily: _line); // magnifyingGlassMinus · zoom_out

  // ---- selected / on (Fill) ----
  // Chosen folder tab (Eric 2026-12-05 "텔레처럼 폴더에 아이콘"): same picture, filled.
  static const personOn = IconData(0xe4c2, fontFamily: _solid); // user
  static const groupOn = IconData(0xe68e, fontFamily: _solid); // usersThree
  static const channelOn = IconData(0xe324, fontFamily: _solid); // megaphone
  static const botOn = IconData(0xe762, fontFamily: _solid); // robot
  static const unreadOn = IconData(0xe218, fontFamily: _solid); // envelopeSimple
  static const folderOn = IconData(0xe24a, fontFamily: _solid); // folder
  static const pinned = IconData(0xe3e2, fontFamily: _solid); // pushPin · pinned mark in a chat row
  static const savedMark = IconData(0xe0ea, fontFamily: _solid); // bookmarkSimple · 저장한 메시지 avatar
  static const chatsOn = IconData(0xe17e, fontFamily: _solid); // chatsCircle · chat_bubble_2_fill
  static const clear = IconData(0xe4f8, fontFamily: _solid); // xCircle · xmark_circle_fill
  static const contactsOn = IconData(0xe4c4, fontFamily: _solid); // userCircle · person_crop_circle_fill
  static const dot = IconData(0xe18a, fontFamily: _solid); // circle · circle_fill
  static const fastForward = IconData(0xe6a6, fontFamily: _solid); // fastForward · forward_fill
  static const pause = IconData(0xe39e, fontFamily: _solid); // pause · pause_fill, pause
  static const pauseCircle = IconData(0xe3a0, fontFamily: _solid); // pauseCircle · pause_circle_fill
  static const phoneOn = IconData(0xe3b8, fontFamily: _solid); // phone · phone_fill
  static const picked = IconData(0xe184, fontFamily: _solid); // checkCircle · checkmark_circle_fill, check_mark_circled_solid, checkmark_alt_circle_fill
  static const pickedSquare = IconData(0xe186, fontFamily: _solid); // checkSquare · checkmark_square_fill
  static const play = IconData(0xe3d0, fontFamily: _solid); // play · play_fill
  static const playCircle = IconData(0xe3d2, fontFamily: _solid); // playCircle · play_circle_fill
  static const remove = IconData(0xe32c, fontFamily: _solid); // minusCircle · minus_circle_fill
  static const rewind = IconData(0xe6a8, fontFamily: _solid); // rewind · backward_fill
  static const settingsOn = IconData(0xe270, fontFamily: _solid); // gear · gear_solid
  static const stop = IconData(0xe46c, fontFamily: _solid); // stop · stop_fill
  static const timerOn = IconData(0xe492, fontFamily: _solid); // timer · timer_fill
  static const verified = IconData(0xe606, fontFamily: _solid); // sealCheck · checkmark_seal_fill

  // ---- topic icons (Eric 2026-12-05: Phosphor, not emoji) ----
  /// Ready-made topic icons, stored in a topic as "p:<key>" (fits the
  /// 8-character icon field), drawn filled in the topic's colour.
  static const topics = <String, IconData>{
    'news': IconData(0xe324, fontFamily: _solid), // megaphone
    'chat': IconData(0xe168, fontFamily: _solid), // chatCircle
    'pin': IconData(0xe3e2, fontFamily: _solid), // pushPin
    'ask': IconData(0xe3e8, fontFamily: _solid), // question
    'idea': IconData(0xe2dc, fontFamily: _solid), // lightbulb
    'cal': IconData(0xe10a, fontFamily: _solid), // calendarBlank
    'study': IconData(0xe62c, fontFamily: _solid), // graduationCap
    'book': IconData(0xe0e6, fontFamily: _solid), // bookOpen
    'code': IconData(0xe1bc, fontFamily: _solid), // code
    'work': IconData(0xe0ee, fontFamily: _solid), // briefcase
    'money': IconData(0xe78e, fontFamily: _solid), // coins
    'shop': IconData(0xe41e, fontFamily: _solid), // shoppingCart
    'home': IconData(0xe2c2, fontFamily: _solid), // house
    'food': IconData(0xe262, fontFamily: _solid), // forkKnife
    'cafe': IconData(0xe1c2, fontFamily: _solid), // coffee
    'fly': IconData(0xe002, fontFamily: _solid), // airplane
    'map': IconData(0xe316, fontFamily: _solid), // mapPin
    'photo': IconData(0xe10e, fontFamily: _solid), // camera
    'art': IconData(0xe6c8, fontFamily: _solid), // palette
    'music': IconData(0xe340, fontFamily: _solid), // musicNotes
    'game': IconData(0xe26e, fontFamily: _solid), // gameController
    'ball': IconData(0xe716, fontFamily: _solid), // soccerBall
    'run': IconData(0xe730, fontFamily: _solid), // personSimpleRun
    'party': IconData(0xe81a, fontFamily: _solid), // confetti
    'heart': IconData(0xe2a8, fontFamily: _solid), // heart
    'fire': IconData(0xe624, fontFamily: _solid), // flame
    'star': IconData(0xe46a, fontFamily: _solid), // star
    'pet': IconData(0xe648, fontFamily: _solid), // pawPrint
  };

  // ---- filled twins (Eric 2026-12-05: tab bar + Settings tiles filled like iOS 27) ----
  /// The same picture filled. Every line icon has a const twin here so the
  /// release build keeps its filled glyph (icon fonts keep only glyphs used
  /// as constants).
  static IconData solid(IconData i) => i.fontFamily == _line ? (_fills[i.codePoint] ?? i) : i;
  static const _fills = <int, IconData>{
    0xe002: IconData(0xe002, fontFamily: _solid),
    0xe006: IconData(0xe006, fontFamily: _solid),
    0xe00c: IconData(0xe00c, fontFamily: _solid),
    0xe010: IconData(0xe010, fontFamily: _solid),
    0xe024: IconData(0xe024, fontFamily: _solid),
    0xe026: IconData(0xe026, fontFamily: _solid),
    0xe028: IconData(0xe028, fontFamily: _solid),
    0xe030: IconData(0xe030, fontFamily: _solid),
    0xe036: IconData(0xe036, fontFamily: _solid),
    0xe038: IconData(0xe038, fontFamily: _solid),
    0xe03e: IconData(0xe03e, fontFamily: _solid),
    0xe040: IconData(0xe040, fontFamily: _solid),
    0xe044: IconData(0xe044, fontFamily: _solid),
    0xe046: IconData(0xe046, fontFamily: _solid),
    0xe05c: IconData(0xe05c, fontFamily: _solid),
    0xe066: IconData(0xe066, fontFamily: _solid),
    0xe06c: IconData(0xe06c, fontFamily: _solid),
    0xe08a: IconData(0xe08a, fontFamily: _solid),
    0xe08c: IconData(0xe08c, fontFamily: _solid),
    0xe08e: IconData(0xe08e, fontFamily: _solid),
    0xe092: IconData(0xe092, fontFamily: _solid),
    0xe094: IconData(0xe094, fontFamily: _solid),
    0xe098: IconData(0xe098, fontFamily: _solid),
    0xe09a: IconData(0xe09a, fontFamily: _solid),
    0xe0a0: IconData(0xe0a0, fontFamily: _solid),
    0xe0a2: IconData(0xe0a2, fontFamily: _solid),
    0xe0a4: IconData(0xe0a4, fontFamily: _solid),
    0xe0ac: IconData(0xe0ac, fontFamily: _solid),
    0xe0b0: IconData(0xe0b0, fontFamily: _solid),
    0xe0c0: IconData(0xe0c0, fontFamily: _solid),
    0xe0c4: IconData(0xe0c4, fontFamily: _solid),
    0xe0ce: IconData(0xe0ce, fontFamily: _solid),
    0xe0d4: IconData(0xe0d4, fontFamily: _solid),
    0xe0e2: IconData(0xe0e2, fontFamily: _solid),
    0xe0ea: IconData(0xe0ea, fontFamily: _solid),
    0xe0f2: IconData(0xe0f2, fontFamily: _solid),
    0xe0f8: IconData(0xe0f8, fontFamily: _solid),
    0xe10a: IconData(0xe10a, fontFamily: _solid),
    0xe10e: IconData(0xe10e, fontFamily: _solid),
    0xe112: IconData(0xe112, fontFamily: _solid),
    0xe136: IconData(0xe136, fontFamily: _solid),
    0xe138: IconData(0xe138, fontFamily: _solid),
    0xe13a: IconData(0xe13a, fontFamily: _solid),
    0xe13c: IconData(0xe13c, fontFamily: _solid),
    0xe140: IconData(0xe140, fontFamily: _solid),
    0xe150: IconData(0xe150, fontFamily: _solid),
    0xe158: IconData(0xe158, fontFamily: _solid),
    0xe168: IconData(0xe168, fontFamily: _solid),
    0xe16c: IconData(0xe16c, fontFamily: _solid),
    0xe17a: IconData(0xe17a, fontFamily: _solid),
    0xe17e: IconData(0xe17e, fontFamily: _solid),
    0xe180: IconData(0xe180, fontFamily: _solid),
    0xe182: IconData(0xe182, fontFamily: _solid),
    0xe184: IconData(0xe184, fontFamily: _solid),
    0xe18a: IconData(0xe18a, fontFamily: _solid),
    0xe18c: IconData(0xe18c, fontFamily: _solid),
    0xe192: IconData(0xe192, fontFamily: _solid),
    0xe194: IconData(0xe194, fontFamily: _solid),
    0xe198: IconData(0xe198, fontFamily: _solid),
    0xe19a: IconData(0xe19a, fontFamily: _solid),
    0xe19e: IconData(0xe19e, fontFamily: _solid),
    0xe1a0: IconData(0xe1a0, fontFamily: _solid),
    0xe1aa: IconData(0xe1aa, fontFamily: _solid),
    0xe1ae: IconData(0xe1ae, fontFamily: _solid),
    0xe1bc: IconData(0xe1bc, fontFamily: _solid),
    0xe1c8: IconData(0xe1c8, fontFamily: _solid),
    0xe1ca: IconData(0xe1ca, fontFamily: _solid),
    0xe1cc: IconData(0xe1cc, fontFamily: _solid),
    0xe1d4: IconData(0xe1d4, fontFamily: _solid),
    0xe1da: IconData(0xe1da, fontFamily: _solid),
    0xe1e0: IconData(0xe1e0, fontFamily: _solid),
    0xe1fe: IconData(0xe1fe, fontFamily: _solid),
    0xe210: IconData(0xe210, fontFamily: _solid),
    0xe214: IconData(0xe214, fontFamily: _solid),
    0xe216: IconData(0xe216, fontFamily: _solid),
    0xe218: IconData(0xe218, fontFamily: _solid),
    0xe220: IconData(0xe220, fontFamily: _solid),
    0xe224: IconData(0xe224, fontFamily: _solid),
    0xe230: IconData(0xe230, fontFamily: _solid),
    0xe23a: IconData(0xe23a, fontFamily: _solid),
    0xe244: IconData(0xe244, fontFamily: _solid),
    0xe24a: IconData(0xe24a, fontFamily: _solid),
    0xe258: IconData(0xe258, fontFamily: _solid),
    0xe268: IconData(0xe268, fontFamily: _solid),
    0xe26e: IconData(0xe26e, fontFamily: _solid),
    0xe270: IconData(0xe270, fontFamily: _solid),
    0xe276: IconData(0xe276, fontFamily: _solid),
    0xe288: IconData(0xe288, fontFamily: _solid),
    0xe29a: IconData(0xe29a, fontFamily: _solid),
    0xe2a2: IconData(0xe2a2, fontFamily: _solid),
    0xe2a6: IconData(0xe2a6, fontFamily: _solid),
    0xe2a8: IconData(0xe2a8, fontFamily: _solid),
    0xe2b2: IconData(0xe2b2, fontFamily: _solid),
    0xe2ca: IconData(0xe2ca, fontFamily: _solid),
    0xe2ce: IconData(0xe2ce, fontFamily: _solid),
    0xe2d8: IconData(0xe2d8, fontFamily: _solid),
    0xe2da: IconData(0xe2da, fontFamily: _solid),
    0xe2dc: IconData(0xe2dc, fontFamily: _solid),
    0xe2de: IconData(0xe2de, fontFamily: _solid),
    0xe2e0: IconData(0xe2e0, fontFamily: _solid),
    0xe2e2: IconData(0xe2e2, fontFamily: _solid),
    0xe2f0: IconData(0xe2f0, fontFamily: _solid),
    0xe2f2: IconData(0xe2f2, fontFamily: _solid),
    0xe2f4: IconData(0xe2f4, fontFamily: _solid),
    0xe2fa: IconData(0xe2fa, fontFamily: _solid),
    0xe306: IconData(0xe306, fontFamily: _solid),
    0xe30c: IconData(0xe30c, fontFamily: _solid),
    0xe30e: IconData(0xe30e, fontFamily: _solid),
    0xe310: IconData(0xe310, fontFamily: _solid),
    0xe316: IconData(0xe316, fontFamily: _solid),
    0xe31a: IconData(0xe31a, fontFamily: _solid),
    0xe31e: IconData(0xe31e, fontFamily: _solid),
    0xe324: IconData(0xe324, fontFamily: _solid),
    0xe326: IconData(0xe326, fontFamily: _solid),
    0xe328: IconData(0xe328, fontFamily: _solid),
    0xe32a: IconData(0xe32a, fontFamily: _solid),
    0xe32c: IconData(0xe32c, fontFamily: _solid),
    0xe330: IconData(0xe330, fontFamily: _solid),
    0xe33c: IconData(0xe33c, fontFamily: _solid),
    0xe340: IconData(0xe340, fontFamily: _solid),
    0xe344: IconData(0xe344, fontFamily: _solid),
    0xe34c: IconData(0xe34c, fontFamily: _solid),
    0xe390: IconData(0xe390, fontFamily: _solid),
    0xe398: IconData(0xe398, fontFamily: _solid),
    0xe39a: IconData(0xe39a, fontFamily: _solid),
    0xe3b4: IconData(0xe3b4, fontFamily: _solid),
    0xe3b8: IconData(0xe3b8, fontFamily: _solid),
    0xe3bc: IconData(0xe3bc, fontFamily: _solid),
    0xe3d2: IconData(0xe3d2, fontFamily: _solid),
    0xe3d4: IconData(0xe3d4, fontFamily: _solid),
    0xe3d6: IconData(0xe3d6, fontFamily: _solid),
    0xe3d8: IconData(0xe3d8, fontFamily: _solid),
    0xe3de: IconData(0xe3de, fontFamily: _solid),
    0xe3e2: IconData(0xe3e2, fontFamily: _solid),
    0xe3e4: IconData(0xe3e4, fontFamily: _solid),
    0xe3e6: IconData(0xe3e6, fontFamily: _solid),
    0xe3e8: IconData(0xe3e8, fontFamily: _solid),
    0xe3ee: IconData(0xe3ee, fontFamily: _solid),
    0xe3f6: IconData(0xe3f6, fontFamily: _solid),
    0xe3f8: IconData(0xe3f8, fontFamily: _solid),
    0xe3fc: IconData(0xe3fc, fontFamily: _solid),
    0xe40a: IconData(0xe40a, fontFamily: _solid),
    0xe40c: IconData(0xe40c, fontFamily: _solid),
    0xe40e: IconData(0xe40e, fontFamily: _solid),
    0xe412: IconData(0xe412, fontFamily: _solid),
    0xe41e: IconData(0xe41e, fontFamily: _solid),
    0xe434: IconData(0xe434, fontFamily: _solid),
    0xe436: IconData(0xe436, fontFamily: _solid),
    0xe44a: IconData(0xe44a, fontFamily: _solid),
    0xe45a: IconData(0xe45a, fontFamily: _solid),
    0xe45e: IconData(0xe45e, fontFamily: _solid),
    0xe464: IconData(0xe464, fontFamily: _solid),
    0xe466: IconData(0xe466, fontFamily: _solid),
    0xe46a: IconData(0xe46a, fontFamily: _solid),
    0xe46e: IconData(0xe46e, fontFamily: _solid),
    0xe472: IconData(0xe472, fontFamily: _solid),
    0xe476: IconData(0xe476, fontFamily: _solid),
    0xe478: IconData(0xe478, fontFamily: _solid),
    0xe484: IconData(0xe484, fontFamily: _solid),
    0xe48a: IconData(0xe48a, fontFamily: _solid),
    0xe48c: IconData(0xe48c, fontFamily: _solid),
    0xe48e: IconData(0xe48e, fontFamily: _solid),
    0xe492: IconData(0xe492, fontFamily: _solid),
    0xe4a6: IconData(0xe4a6, fontFamily: _solid),
    0xe4c2: IconData(0xe4c2, fontFamily: _solid),
    0xe4c4: IconData(0xe4c4, fontFamily: _solid),
    0xe4c8: IconData(0xe4c8, fontFamily: _solid),
    0xe4ca: IconData(0xe4ca, fontFamily: _solid),
    0xe4ce: IconData(0xe4ce, fontFamily: _solid),
    0xe4d0: IconData(0xe4d0, fontFamily: _solid),
    0xe4d4: IconData(0xe4d4, fontFamily: _solid),
    0xe4d6: IconData(0xe4d6, fontFamily: _solid),
    0xe4da: IconData(0xe4da, fontFamily: _solid),
    0xe4e0: IconData(0xe4e0, fontFamily: _solid),
    0xe4e2: IconData(0xe4e2, fontFamily: _solid),
    0xe4e4: IconData(0xe4e4, fontFamily: _solid),
    0xe4ea: IconData(0xe4ea, fontFamily: _solid),
    0xe4f6: IconData(0xe4f6, fontFamily: _solid),
    0xe4f8: IconData(0xe4f8, fontFamily: _solid),
    0xe53c: IconData(0xe53c, fontFamily: _solid),
    0xe540: IconData(0xe540, fontFamily: _solid),
    0xe546: IconData(0xe546, fontFamily: _solid),
    0xe560: IconData(0xe560, fontFamily: _solid),
    0xe566: IconData(0xe566, fontFamily: _solid),
    0xe568: IconData(0xe568, fontFamily: _solid),
    0xe57e: IconData(0xe57e, fontFamily: _solid),
    0xe586: IconData(0xe586, fontFamily: _solid),
    0xe58e: IconData(0xe58e, fontFamily: _solid),
    0xe5a2: IconData(0xe5a2, fontFamily: _solid),
    0xe5aa: IconData(0xe5aa, fontFamily: _solid),
    0xe5ac: IconData(0xe5ac, fontFamily: _solid),
    0xe5c4: IconData(0xe5c4, fontFamily: _solid),
    0xe5c6: IconData(0xe5c6, fontFamily: _solid),
    0xe5d4: IconData(0xe5d4, fontFamily: _solid),
    0xe5da: IconData(0xe5da, fontFamily: _solid),
    0xe5de: IconData(0xe5de, fontFamily: _solid),
    0xe5f4: IconData(0xe5f4, fontFamily: _solid),
    0xe624: IconData(0xe624, fontFamily: _solid),
    0xe648: IconData(0xe648, fontFamily: _solid),
    0xe660: IconData(0xe660, fontFamily: _solid),
    0xe662: IconData(0xe662, fontFamily: _solid),
    0xe68e: IconData(0xe68e, fontFamily: _solid),
    0xe69a: IconData(0xe69a, fontFamily: _solid),
    0xe6a2: IconData(0xe6a2, fontFamily: _solid),
    0xe6b6: IconData(0xe6b6, fontFamily: _solid),
    0xe6da: IconData(0xe6da, fontFamily: _solid),
    0xe6ee: IconData(0xe6ee, fontFamily: _solid),
    0xe6f0: IconData(0xe6f0, fontFamily: _solid),
    0xe6fc: IconData(0xe6fc, fontFamily: _solid),
    0xe708: IconData(0xe708, fontFamily: _solid),
    0xe714: IconData(0xe714, fontFamily: _solid),
    0xe724: IconData(0xe724, fontFamily: _solid),
    0xe75e: IconData(0xe75e, fontFamily: _solid),
    0xe762: IconData(0xe762, fontFamily: _solid),
    0xe792: IconData(0xe792, fontFamily: _solid),
    0xe7a4: IconData(0xe7a4, fontFamily: _solid),
    0xe802: IconData(0xe802, fontFamily: _solid),
    0xe836: IconData(0xe836, fontFamily: _solid),
    0xea84: IconData(0xea84, fontFamily: _solid),
    0xeab6: IconData(0xeab6, fontFamily: _solid),
    0xeac2: IconData(0xeac2, fontFamily: _solid),
    0xeae0: IconData(0xeae0, fontFamily: _solid),
    0xeaf0: IconData(0xeaf0, fontFamily: _solid),
    0xeb0a: IconData(0xeb0a, fontFamily: _solid),
    0xeb46: IconData(0xeb46, fontFamily: _solid),
    0xebb6: IconData(0xebb6, fontFamily: _solid),
    0xebc6: IconData(0xebc6, fontFamily: _solid),
    0xec38: IconData(0xec38, fontFamily: _solid),
    0xec56: IconData(0xec56, fontFamily: _solid),
    0xec92: IconData(0xec92, fontFamily: _solid),
  };
}
