const tabs = [...document.querySelectorAll<HTMLButtonElement>('[role=tab]')];
function select(active: HTMLButtonElement) {
  tabs.forEach(tab => {
    const selected = tab === active;
    tab.setAttribute('aria-selected', String(selected));
    tab.tabIndex = selected ? 0 : -1;
    document.getElementById(tab.getAttribute('aria-controls')!)!.hidden = !selected;
  });
}

tabs.forEach((tab, i) => {
  tab.addEventListener('click', () => select(tab));
  tab.addEventListener('keydown', event => {
    const next = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    const target = tabs[(next + tabs.length) % tabs.length];
    select(target);
    target.focus();
  });
});

const compare = document.querySelector<HTMLElement>('.compare')!;
const slider = compare.querySelector('input')!;
slider.addEventListener('input', () => compare.style.setProperty('--pos', slider.value + '%'));

const menu = document.querySelector<HTMLButtonElement>('.menu')!;
const nav = document.querySelector('nav')!;
function openMenu(open: boolean) {
  menu.setAttribute('aria-expanded', String(open));
  nav.classList.toggle('open', open);
}
menu.addEventListener('click', () => {
  const open = !nav.classList.contains('open');
  openMenu(open);
  if (open) nav.querySelector('a')!.focus();
});
document.addEventListener('click', e => {
  if (!menu.contains(e.target as Node)) openMenu(false);
});
document.addEventListener('keydown', e => {
  if (e.key === 'Escape' && nav.classList.contains('open')) {
    openMenu(false);
    menu.focus();
  }
});

const preview = document.querySelector('dialog')!;
const close = preview.querySelector('button')!;
for (const button of document.querySelectorAll<HTMLButtonElement>('.enlarge')) {
  const frame = button.closest<HTMLElement>('.window')!;
  const panel = frame.parentElement!;
  button.addEventListener('click', () => {
    panel.style.paddingTop = frame.offsetHeight + "px";
    preview.prepend(frame);
    preview.showModal();
    preview.scrollLeft = (preview.scrollWidth - preview.clientWidth) / 2;
    close.focus();
    preview.addEventListener('close', () => {
      panel.style.paddingTop = "";
      panel.prepend(frame);
      button.focus({preventScroll:true});
    }, {once:true});
  });
}
preview.addEventListener('click', e => {
  if (e.target === preview || close.contains(e.target as Node)) preview.close();
});
