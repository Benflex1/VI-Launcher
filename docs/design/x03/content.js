// The same content and states for both directions. Versions and numbers are
// examples; mod names and texts are from aVIary's public list (MIT).
const ICONS = {
 "Play": "<line x1=\"6\" x2=\"10\" y1=\"11\" y2=\"11\"/><line x1=\"8\" x2=\"8\" y1=\"9\" y2=\"13\"/><line x1=\"15\" x2=\"15.01\" y1=\"12\" y2=\"12\"/><line x1=\"18\" x2=\"18.01\" y1=\"10\" y2=\"10\"/><path d=\"M17.32 5H6.68a4 4 0 0 0-3.978 3.59c-.006.052-.01.101-.017.152C2.604 9.416 2 14.456 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.414-1.414A2 2 0 0 1 9.828 16h4.344a2 2 0 0 1 1.414.586L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.545-.604-6.584-.685-7.258-.007-.05-.011-.1-.017-.151A4 4 0 0 0 17.32 5z\"/>",
 "Graphics": "<line x1=\"21\" x2=\"14\" y1=\"4\" y2=\"4\"/><line x1=\"10\" x2=\"3\" y1=\"4\" y2=\"4\"/><line x1=\"21\" x2=\"12\" y1=\"12\" y2=\"12\"/><line x1=\"8\" x2=\"3\" y1=\"12\" y2=\"12\"/><line x1=\"21\" x2=\"16\" y1=\"20\" y2=\"20\"/><line x1=\"12\" x2=\"3\" y1=\"20\" y2=\"20\"/><line x1=\"14\" x2=\"14\" y1=\"2\" y2=\"6\"/><line x1=\"8\" x2=\"8\" y1=\"10\" y2=\"14\"/><line x1=\"16\" x2=\"16\" y1=\"18\" y2=\"22\"/>",
 "Runtimes": "<path d=\"M2.97 12.92A2 2 0 0 0 2 14.63v3.24a2 2 0 0 0 .97 1.71l3 1.8a2 2 0 0 0 2.06 0L12 19v-5.5l-5-3-4.03 2.42Z\"/><path d=\"m7 16.5-4.74-2.85\"/><path d=\"m7 16.5 5-3\"/><path d=\"M7 16.5v5.17\"/><path d=\"M12 13.5V19l3.97 2.38a2 2 0 0 0 2.06 0l3-1.8a2 2 0 0 0 .97-1.71v-3.24a2 2 0 0 0-.97-1.71L17 10.5l-5 3Z\"/><path d=\"m17 16.5-5-3\"/><path d=\"m17 16.5 4.74-2.85\"/><path d=\"M17 16.5v5.17\"/><path d=\"M7.97 4.42A2 2 0 0 0 7 6.13v4.37l5 3 5-3V6.13a2 2 0 0 0-.97-1.71l-3-1.8a2 2 0 0 0-2.06 0l-3 1.8Z\"/><path d=\"M12 8 7.26 5.15\"/><path d=\"m12 8 4.74-2.85\"/><path d=\"M12 13.5V8\"/>",
 "Mods": "<path d=\"M15.39 4.39a1 1 0 0 0 1.68-.474 2.5 2.5 0 1 1 3.014 3.015 1 1 0 0 0-.474 1.68l1.683 1.682a2.414 2.414 0 0 1 0 3.414L19.61 15.39a1 1 0 0 1-1.68-.474 2.5 2.5 0 1 0-3.014 3.015 1 1 0 0 1 .474 1.68l-1.683 1.682a2.414 2.414 0 0 1-3.414 0L8.61 19.61a1 1 0 0 0-1.68.474 2.5 2.5 0 1 1-3.014-3.015 1 1 0 0 0 .474-1.68l-1.683-1.682a2.414 2.414 0 0 1 0-3.414L4.39 8.61a1 1 0 0 1 1.68.474 2.5 2.5 0 1 0 3.014-3.015 1 1 0 0 1-.474-1.68l1.683-1.682a2.414 2.414 0 0 1 3.414 0z\"/>",
 "Saves": "<line x1=\"22\" x2=\"2\" y1=\"12\" y2=\"12\"/><path d=\"M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z\"/><line x1=\"6\" x2=\"6.01\" y1=\"16\" y2=\"16\"/><line x1=\"10\" x2=\"10.01\" y1=\"16\" y2=\"16\"/>",
 "Diagnostics": "<path d=\"M22 12h-2.48a2 2 0 0 0-1.93 1.46l-2.35 8.36a.25.25 0 0 1-.48 0L9.24 2.18a.25.25 0 0 0-.48 0l-2.35 8.36A2 2 0 0 1 4.49 12H2\"/>",
 "Settings": "<path d=\"M20 7h-9\"/><path d=\"M14 17H5\"/><circle cx=\"17\" cy=\"17\" r=\"3\"/><circle cx=\"7\" cy=\"7\" r=\"3\"/>",
 "play": "<polygon points=\"6 3 20 12 6 21 6 3\"/>",
 "search": "<path d=\"m21 21-4.34-4.34\"/><circle cx=\"11\" cy=\"11\" r=\"8\"/>",
 "check": "<path d=\"M20 6 9 17l-5-5\"/>",
 "warn": "<path d=\"m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3\"/><path d=\"M12 9v4\"/><path d=\"M12 17h.01\"/>",
 "download": "<path d=\"M12 15V3\"/><path d=\"M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4\"/><path d=\"m7 10 5 5 5-5\"/>",
 "x": "<path d=\"M18 6 6 18\"/><path d=\"m6 6 12 12\"/>",
 "min": "<path d=\"M5 12h14\"/>",
 "max": "<rect width=\"18\" height=\"18\" x=\"3\" y=\"3\" rx=\"2\"/>",
 "down": "<path d=\"m6 9 6 6 6-6\"/>",
 "shield": "<path d=\"M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z\"/><path d=\"m9 12 2 2 4-4\"/>",
 "folder": "<path d=\"m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2\"/>",
 "saves": "<path d=\"M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8\"/><path d=\"M3 3v5h5\"/><path d=\"M12 7v5l4 2\"/>",
 "update": "<path d=\"m5 12 7-7 7 7\"/><path d=\"M12 19V5\"/>",
 "ban": "<circle cx=\"12\" cy=\"12\" r=\"10\"/><path d=\"m4.9 4.9 14.2 14.2\"/>",
 "back": "<path d=\"m15 18-6-6 6-6\"/>",
 "link": "<path d=\"M15 3h6v6\"/><path d=\"M10 14 21 3\"/><path d=\"M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6\"/>",
 "more": "<circle cx=\"12\" cy=\"12\" r=\"1\"/><circle cx=\"19\" cy=\"12\" r=\"1\"/><circle cx=\"5\" cy=\"12\" r=\"1\"/>"
}
const icon = (name, size = 16, extra = '') => `<svg class="icon" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" ${extra}>${ICONS[name]}</svg>`
const query = new URLSearchParams(location.search)
const page = query.get('page') ?? 'play'
const pages = ['Play', 'Graphics', 'Runtimes', 'Mods', 'Saves', 'Diagnostics', 'Settings']
const current = page === 'preparing' ? 'Play' : page === 'mod' ? 'Mods' : page[0].toUpperCase() + page.slice(1)

const choices = [
  ['Runtime', 'LarpCity 1.9.0'], ['Mods', 'On, 4 mods'], ['Graphics', 'Recommended'],
  ['Upscaler', 'FSR 4'], ['Frame generation', 'Off'], ['Network', 'Blocked'],
]
const offer = {
  title: 'Your latest saves are in PengVIn',
  text: 'Saved 24 Dec 2026, 21:40. LarpCity was last saved 22 Dec 2026, 18:05.',
}
const last = [['Played', '1 h 12 min'], ['Average', '71 FPS'], ['1 % low', '54 FPS']]
const preparing = { share: 38, text: '9,874 of 25,985 shaders', note: 'Only the first time with a new version or graphics driver. Cancel keeps what is done.' }

const runtimes = [
  { id: 'larpcity', name: 'LarpCity', version: '1.9.0', state: 'used', text: 'The upstream larp runtime, Linux package.', from: 'Installed from git.larpcity.xyz/larpcity/larp', update: '1.9.1' },
  { id: 'pengvin', name: 'PengVIn', version: '0.3.1', state: 'changed', text: 'Native Linux runtime, no Proton needed. Made for AMD Radeon RX 6000 and newer.', from: 'Built from source', warn: 'Its files changed since you trusted it. Play asks once before it runs.' },
  { id: 'bogdy', name: 'VIctory Bogdy', version: '3.1.1', state: 'installing', text: 'VIctory-based runtime for AMD Radeon cards only, RX 6000 and newer.', from: 'git.victorybogdy.com', share: 62, progress: 'Downloading, 181 of 292 MB' },
  { id: 'vodka', name: 'VODKA', state: 'ended', text: 'Its developer ended the project on 24 December 2026. An installed copy keeps working.' },
]

const categories = ['All', 'Gameplay', 'Vehicles', 'Music', 'Camera', 'Menus', 'Tools']
// The pictures are cut from the launcher's own artwork; the real ones come from each mod's page.
const mods = [
  { id: 'cinecam', name: 'CineCam', author: 'etaif725', text: 'Full control of the car camera, with cinematic shots, drone and chase cameras, plus 3D GPS turn arrows.', state: 'installing', share: 40, art: ['vice-sunset', '96% 40%', 260] },
  { id: 'chaos-vi', name: 'Chaos VI', author: 'Ghostdudes', text: 'A random effect every so often, 120 in all. Twitch chat can vote.', state: 'update', art: ['basalt', '30% 30%', 180] },
  { id: 'bank-heist', name: 'Bank Heist Mod', author: 'SIEMIPIER', text: 'Rob the eight bank vaults as Lucia: cut the alarm, drill the door and get away.', state: 'blocked', why: 'Needs an older VISE', art: ['basalt', '88% 30%', 240] },
  { id: 'companion-pets', name: 'Companion Pets', author: 'kadiratesdev', text: 'A dog, cat or alligator companion that follows you, with commands, feeding and attack targets.', state: 'none', art: ['biscayne', '60% 96%', 230] },
  { id: 'controller-icons', name: 'Controller Icons', author: 'thyaguster', text: 'Swaps the on-screen button prompts to Xbox, PlayStation, Switch or keyboard and mouse icons, with a bindings editor.', state: 'installed', art: ['biscayne', '8% 30%', 200] },
  { id: 'completionist-vi', name: 'CompletionistVI', author: 'bigFloofster', text: 'Shows what is left for 100% and plans a route there.', state: 'none', art: ['vice-sunset', '40% 84%', 280] },
  { id: 'auxvi', name: 'AuxVI', author: 'MenfaMAN', text: "Your Spotify library with covers inside the game's radio menu, while you drive or on foot.", state: 'none', art: ['vice-sunset', '70% 6%', 240] },
  { id: 'blackline', name: 'Blackline Private', author: 'Ghosty224', text: 'Work as a private chauffeur, with bookings in an app on the phone.', state: 'none', art: ['biscayne', '92% 88%', 300] },
]
const art = ([file, at, size]) => `background-image:url(../../../public/${file}.webp);background-position:${at};background-size:${size}%`
const details = [['Version', '2.1.0, 24 Dec 2026'], ['Size', '17.2 MB'], ['Licence', 'MIT'], ['Source', 'github.com/etaif725/CineCam'], ['Also installs', 'VISE 0.9.8'], ['Key', 'F2']]
const consent = 'This mod runs code inside the game. It is published by etaif725. VI Launcher checks that the file is the listed one, not what it does.'
