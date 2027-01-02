// Иконки линиями (как в макете). Один компонент, имя иконки — пропсом.
import Svg, { Circle, Path, Rect } from 'react-native-svg';
import { C } from './theme';

const PATHS = {
  lock: (c) => (<><Rect x="5" y="11" width="14" height="9" rx="2" stroke={c} /><Path d="M8 11V8a4 4 0 0 1 8 0v3" stroke={c} /></>),
  unlock: (c) => (<><Rect x="5" y="11" width="14" height="9" rx="2" stroke={c} /><Path d="M8 11V8a4 4 0 0 1 7.5-2" stroke={c} /></>),
  moon: (c) => <Path d="M20 14A8 8 0 1 1 10 4a6 6 0 0 0 10 10z" stroke={c} />,
  power: (c) => (<><Path d="M12 3v8" stroke={c} /><Path d="M6.5 7a8 8 0 1 0 11 0" stroke={c} /></>),
  camera: (c) => (<><Rect x="3" y="6" width="18" height="13" rx="2" stroke={c} /><Circle cx="12" cy="12.5" r="3.5" stroke={c} /><Path d="M8 6l1.5-2h5L16 6" stroke={c} /></>),
  expand: (c) => <Path d="M14 4h6v6M10 20H4v-6M20 4l-6.5 6.5M4 20l6.5-6.5" stroke={c} />,
  shrink: (c) => <Path d="M20 10h-6V4M4 14h6v6M14 10l6.5-6.5M10 14l-6.5 6.5" stroke={c} />,
  gear: (c) => (<><Path d="M12.2 2h-.4a2 2 0 0 0-2 2v.2a2 2 0 0 1-1 1.7l-.4.3a2 2 0 0 1-2 0l-.2-.1a2 2 0 0 0-2.7.7l-.2.4a2 2 0 0 0 .7 2.7l.2.1a2 2 0 0 1 1 1.7v.5a2 2 0 0 1-1 1.7l-.2.1a2 2 0 0 0-.7 2.7l.2.4a2 2 0 0 0 2.7.7l.2-.1a2 2 0 0 1 2 0l.4.3a2 2 0 0 1 1 1.7v.2a2 2 0 0 0 2 2h.4a2 2 0 0 0 2-2v-.2a2 2 0 0 1 1-1.7l.4-.3a2 2 0 0 1 2 0l.2.1a2 2 0 0 0 2.7-.7l.2-.4a2 2 0 0 0-.7-2.7l-.2-.1a2 2 0 0 1-1-1.7v-.5a2 2 0 0 1 1-1.7l.2-.1a2 2 0 0 0 .7-2.7l-.2-.4a2 2 0 0 0-2.7-.7l-.2.1a2 2 0 0 1-2 0l-.4-.3a2 2 0 0 1-1-1.7V4a2 2 0 0 0-2-2z" stroke={c} /><Circle cx="12" cy="12" r="3" stroke={c} /></>),
  home: (c) => <Path d="M3 11 12 4l9 7v9H3z" stroke={c} />,
  screenOff: (c) => (<><Path d="M8 5h11a2 2 0 0 1 2 2v8a2 2 0 0 1-.6 1.4M16 17H5a2 2 0 0 1-2-2V7a2 2 0 0 1 1-1.7M8 21h8M4 3l16 17" stroke={c} /></>),
  quiet: (c) => (<><Rect x="3" y="5" width="18" height="12" rx="2" stroke={c} /><Path d="M8 21h8M14.6 12.4A3.6 3.6 0 1 1 11 7.6a2.8 2.8 0 0 0 3.6 4.8z" stroke={c} /></>),
  fan: (c) => (<><Circle cx="12" cy="12" r="1.8" stroke={c} /><Path d="M12 10.2C9 8 9.5 3.5 13 3.5s3.5 4.2-1 6.7M13.6 13c3.4-1.5 7.1 1.1 5.3 4.1s-5.4.9-5.3-4.1M10.4 13c.4 3.7-3.7 5.7-5.4 2.7s1.2-5.2 5.4-2.7" stroke={c} /></>),
  monitor: (c) => (<><Rect x="3" y="5" width="18" height="12" rx="2" stroke={c} /><Path d="M8 21h8" stroke={c} /></>),
  pulse: (c) => <Path d="M3 12h4l3-8 4 16 3-8h4" stroke={c} />,
  qr: (c) => (<><Rect x="3" y="3" width="7" height="7" rx="1.5" stroke={c} /><Rect x="14" y="3" width="7" height="7" rx="1.5" stroke={c} /><Rect x="3" y="14" width="7" height="7" rx="1.5" stroke={c} /><Path d="M14 14h3v3M21 14v.01M14 21h.01M17.5 21H21v-3.5" stroke={c} /></>),
  laptop: (c) => (<><Rect x="4" y="5" width="16" height="11" rx="2" stroke={c} /><Path d="M2 19h20" stroke={c} /></>),
  // ПК в списке: экран — мордочка с ушками
  catLaptop: (c) => (<><Path d="M4.5 8.5V3.2l3.6 2.6h7.8l3.6-2.6V13a2 2 0 0 1-2 2h-11a2 2 0 0 1-2-2z" fill={c} fillOpacity={0.2} stroke={c} /><Path d="M9.3 10h.01M14.7 10h.01" stroke={c} strokeWidth={2.2} /><Path d="M11.2 12.2l.8.6.8-.6" stroke={c} strokeWidth={1.3} /><Path d="M2 18h20l-.7 1.3a1.6 1.6 0 0 1-1.4.8H4.1a1.6 1.6 0 0 1-1.4-.8z" fill={c} fillOpacity={0.2} stroke={c} /></>),
  catPc: (c) => (<><Path d="M2.5 8V2.6l4 2.8h11l4-2.8V14a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2z" fill={c} fillOpacity={0.2} stroke={c} /><Path d="M8.6 10h.01M15.4 10h.01" stroke={c} strokeWidth={2.3} /><Path d="M11 12.6l1 .8 1-.8" stroke={c} strokeWidth={1.4} /><Path d="M12 16v4.2M8 20.2h8" stroke={c} /></>),
  refresh: (c) => (<><Path d="M20 11a8 8 0 0 0-14.5-4.5L4 8" stroke={c} /><Path d="M4 4v4h4" stroke={c} /><Path d="M4 13a8 8 0 0 0 14.5 4.5L20 16" stroke={c} /><Path d="M20 20v-4h-4" stroke={c} /></>),
  back: (c) => <Path d="M15 5l-7 7 7 7" stroke={c} />,
  chevron: (c) => <Path d="M9 5l7 7-7 7" stroke={c} />,
  key: (c) => (<><Circle cx="8" cy="15" r="4" stroke={c} /><Path d="M11 12l9-9M17 6l3 3M15 8l2 2" stroke={c} /></>),
  box: (c) => (<><Path d="M4 8l8-4 8 4v8l-8 4-8-4z" stroke={c} /><Path d="M4 8l8 4 8-4M12 12v8" stroke={c} /></>),
  puzzle: (c) => (<Path d="M9 4h3a2 2 0 1 1 4 0h3v5a2 2 0 1 0 0 4v6H5v-6a2 2 0 1 0 0-4V4z" stroke={c} />),
  drive: (c) => (<><Rect x="3" y="6" width="18" height="12" rx="3" stroke={c} /><Path d="M7 14h4" stroke={c} /><Circle cx="16.5" cy="14" r="1" fill={c} stroke="none" /></>),
  clipboard: (c) => (<><Rect x="6" y="4" width="12" height="17" rx="2" stroke={c} /><Path d="M9 4.5V3h6v1.5M9 10h6M9 14h4" stroke={c} /></>),
  search: (c) => (<><Circle cx="11" cy="11" r="6.5" stroke={c} /><Path d="M16 16l4.5 4.5" stroke={c} /></>),
  folder: (c) => <Path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" stroke={c} />,
  file: (c) => (<><Path d="M6 3h8l5 5v13H6z" stroke={c} /><Path d="M14 3v5h5" stroke={c} /></>),
  upload: (c) => (<><Path d="M12 16V4M7 9l5-5 5 5" stroke={c} /><Path d="M4 16v4h16v-4" stroke={c} /></>),
  download: (c) => (<><Path d="M12 4v12M7 11l5 5 5-5" stroke={c} /><Path d="M4 16v4h16v-4" stroke={c} /></>),
  play: (c) => <Path d="M8 5l11 7-11 7z" stroke={c} />,
  pause: (c) => <Path d="M8 5v14M16 5v14" stroke={c} />,
  next: (c) => <Path d="M6 6l9 6-9 6zM18 6v12" stroke={c} />,
  prev: (c) => <Path d="M18 6l-9 6 9 6zM6 6v12" stroke={c} />,
  sound: (c) => <Path d="M4 10v4h4l5 4V6L8 10zM16.5 9a4 4 0 0 1 0 6M19 6.5a8 8 0 0 1 0 11" stroke={c} />,
  mute: (c) => <Path d="M4 10v4h4l5 4V6L8 10zM17 10l4 4M21 10l-4 4" stroke={c} />,
  music: (c) => (<><Path d="M9 18V6l10-2v12" stroke={c} /><Circle cx="6.5" cy="18" r="2.5" stroke={c} /><Circle cx="16.5" cy="16" r="2.5" stroke={c} /></>),
  game: (c) => (<><Path d="M7 7h10a5 5 0 0 1 4.8 6.2l-.8 3a2.6 2.6 0 0 1-4.6.8L15 15H9l-1.4 2a2.6 2.6 0 0 1-4.6-.8l-.8-3A5 5 0 0 1 7 7z" stroke={c} /><Path d="M8 9.8v3M6.5 11.3h3M15.5 11.3h.01M17.5 11.3h.01" stroke={c} /></>),
  star: (c) => <Path d="M12 4l2.5 5.1 5.6.8-4 4 .9 5.6-5-2.7-5 2.7.9-5.6-4-4 5.6-.8z" stroke={c} />,
  cat: (c) => (<><Path d="M5 10V4l4 3a9 9 0 0 1 6 0l4-3v6a7.5 7.5 0 1 1-14 0z" stroke={c} /><Path d="M9.5 12.5h.01M14.5 12.5h.01M11 15.5l1 .8 1-.8" stroke={c} /></>),
  grip: (c) => <Path d="M5 9h14M5 15h14" stroke={c} />,
  more: (c) => (<><Circle cx="5" cy="12" r="1" stroke={c} /><Circle cx="12" cy="12" r="1" stroke={c} /><Circle cx="19" cy="12" r="1" stroke={c} /></>),
};

export default function Icon({ name, color = C.text, size = 22 }) {
  const draw = PATHS[name];
  return (
    <Svg width={size} height={size} viewBox="0 0 24 24" fill="none" strokeWidth={1.8}
         strokeLinecap="round" strokeLinejoin="round">
      {draw ? draw(color) : null}
    </Svg>
  );
}
