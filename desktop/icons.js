"use strict";
const paths={
 home:`<rect x="2.5" y="4" width="19" height="16" rx="4"/><path class="door" d="m7 9 3.5 3L7 15"/><path class="cursor" d="M13 15h4"/>`,
 folder:`<path d="M3 18V6a2 2 0 0 1 2-2h5l2.5 3H19a2 2 0 0 1 2 2v1"/><path class="flap" d="M2.5 11.5A1.5 1.5 0 0 1 4 10h16a1.5 1.5 0 0 1 1.5 1.8L20 19a2 2 0 0 1-2 1H6a2 2 0 0 1-2-1Z"/>`,
 models:`<path class="top" d="m2 8 10-5 10 5-10 5Z"/><path d="m2 12 10 5 10-5"/><path class="base" d="m2 16 10 5 10-5"/>`,
 compass:`<path d="M4 7h16M4 17h16"/><rect class="slider1" x="7" y="4" width="4" height="6" rx="1.8" fill="var(--knob,#fff)"/><rect class="slider2" x="14" y="14" width="4" height="6" rx="1.8" fill="var(--knob,#fff)"/>`,
 diff:`<rect x="4" y="3" width="16" height="18" rx="3"/><path class="plus" d="M9 9h6m-3-3v6"/><path class="minus" d="M9 16h6"/>`,
 lab:`<rect x="3" y="5" width="16" height="16" rx="5"/><path class="play" d="M9 10v6l5-3Z" fill="currentColor"/><path class="shine" d="M19 1v8m-4-4h8" stroke-width="2.4" stroke="var(--knob,#fff)"/><path class="shine" d="M19 1v8m-4-4h8"/>`,
 settings:`<path d="m9 4 1-2h4l1 2 2 .9 2.2-.2 2 3.6L20 10v4l1.2 1.7-2 3.6-2.2-.2-2 .9-1 2h-4l-1-2-2-.9-2.2.2-2-3.6L4 14v-4L2.8 8.3l2-3.6 2.2.2Z"/><circle cx="12" cy="12" r="3.4"/>`,
 shield:`<path d="M12 2.5 4 6v5c0 5 3.5 8.5 8 10.5 4.5-2 8-5.5 8-10.5V6Z"/><path class="tick" d="m8.5 12 2.4 2.4 4.9-5"/>`,
 plus:"M5 12h14M12 5v14", close:"m6 6 12 12M6 18 18 6", down:"m6 9 6 6 6-6", right:"m9 6 6 6-6 6",
 up:"M12 19V5m-6 6 6-6 6 6", back:"M19 12H5m6 6-6-6 6-6", next:"M5 12h14m-6 6 6-6-6-6",
 check:"M4 12.5 9 17l11-11", edit:"m4 15 11.5-11.5a3 3 0 0 1 4.5 4.5L8.5 19.5l-5 1Z M13 6l5 5",
 trash:"M3 6h18M9 6V3h6v3M5 6l1 15h12l1-15m-9 4v7m4-7v7",
 spark:"M10 3Q10 12 2 13q8 0 8 9 0-9 8-9-8-1-8-10ZM19 2v6m-3-3h6",
 code:"m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16",
 bug:"M8 8a4 4 0 0 1 8 0m-9 0h10v8a5 5 0 0 1-10 0Z M12 12v9M4 5l3 4m-4 4h4m-4 6 4-3m13-11-3 4m4 4h-4m4 6-4-3M10 4 8 2m6 2 2-2",
 search:`<circle cx="10.5" cy="10.5" r="7"/><path d="m16 16 5 5"/>`,
 pin:"m8 3 13 13m-9-9-6 4-3 1 9 9 1-3 4-6M7.5 16.5 3 21", star:"m12 2 3 6.3 7 .9-5 5 1.3 7-6.3-3.3-6.3 3.3 1.3-7-5-5 7-.9Z",
 lock:`<rect x="5" y="10" width="14" height="11" rx="2"/><path d="M8 10V7a4 4 0 1 1 8 0v3m-4 5v2"/>`,
 eye:`<circle cx="12" cy="12" r="3"/><path d="M2 12q10-14 20 0-10 14-20 0Z"/>`,
 undo:"M4 4v6h6M4 10a9 9 0 1 1 2 8", stop:`<rect x="5" y="5" width="14" height="14" rx="3" fill="currentColor"/>`,
 chat:"M21 12a9 9 0 0 1-9 9 10 10 0 0 1-5-1l-5 1 2-5a9 9 0 1 1 17-4Z",
 terminal:"M4 5l7 7-7 7m8-1h8", copy:`<rect x="8" y="8" width="12" height="13" rx="2"/><path d="M15 8V5q0-2-2-2H5q-2 0-2 2v9q0 2 2 2h3"/>`,
};
function icon(name,size=18) {
 const d=paths[name];
 return `<svg class="ico i-${name}" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${d[0]==="<"?d:`<path d="${d}"/>`}</svg>`;
}
const ribbon=`<svg aria-hidden="true" class="ribbon" viewBox="0 0 108 76" fill="none">
<defs>
 <linearGradient id="arc" x1=".08" y1=".1" x2="1" y2=".85"><stop stop-color="#64cdfd"/><stop offset=".56" stop-color="#458dfc"/><stop offset="1" stop-color="#265fe8"/></linearGradient>
 <linearGradient id="turn" x1=".3" x2=".8" y2="1"><stop stop-color="#72dcff"/><stop offset=".6" stop-color="#3981f5"/><stop offset="1" stop-color="#1654dc"/></linearGradient>
</defs>
<path d="M9 59V36C9 16 42 16 42 36v23" stroke="url(#arc)" stroke-width="13" stroke-linecap="round"/>
<path d="M42 59V36C42 16 75 16 75 36v23" stroke="url(#turn)" stroke-width="13" stroke-linecap="round"/>
<path d="M90 62h12" stroke="#111a2d" stroke-width="6.5" stroke-linecap="round"/>
<path class="twinkle" d="M89 1Q89 12 100 12Q89 12 89 23Q89 12 78 12Q89 12 89 1" fill="#448aff"/>
</svg>`;
