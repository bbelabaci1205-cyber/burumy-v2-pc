// 관리자 연습판: runs the real admin page code (wasm) with sample data.
import init, { Board } from './burumy_admin_board.js';

const LABEL = { owner: '주인', helper: '도우미' };
let board;
let path = '/';

function render(json) {
  const r = JSON.parse(json);
  if (r.status === 303 && r.location) {
    path = r.location;
    return render(board.request('GET', path, ''));
  }
  const doc = new DOMParser().parseFromString(r.body, 'text/html');
  document.getElementById('pagestyle').textContent = [...doc.querySelectorAll('style')].map(s => s.textContent).join('\n');
  // Our own page code; every user-supplied value in it is escaped by the page.
  doc.querySelectorAll('script').forEach(s => s.remove());
  document.getElementById('page').innerHTML = doc.body.innerHTML;
  people();
}

function people() {
  const who = board.who();
  const box = document.getElementById('people');
  box.textContent = '';
  for (const p of board.people().split(',')) {
    const [name, role, state] = p.split(':');
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = `${name} (${LABEL[role] || role}${state === 'off' ? ', 꺼짐' : ''})`;
    if (name === who) b.className = 'on';
    b.onclick = () => {
      if (!board.switch_to(name)) { alert('꺼진 관리자는 들어갈 수 없어요.'); return; }
      path = '/';
      render(board.request('GET', path, ''));
    };
    box.appendChild(b);
  }
}

document.getElementById('page').addEventListener('submit', e => {
  e.preventDefault();
  const f = e.target;
  const action = new URL(f.getAttribute('action') || '/', location.origin).pathname;
  const body = new URLSearchParams(new FormData(f)).toString();
  if (action === '/login') {
    const name = new FormData(f).get('name') || 'eric';
    if (!board.sign_in(String(name).trim().toLowerCase())) { alert('연습판 관리자: eric, jiho, mina'); return; }
    path = '/';
    return render(board.request('GET', path, ''));
  }
  render(board.request('POST', action, body));
  window.scrollTo(0, 0);
});

document.getElementById('page').addEventListener('click', e => {
  const a = e.target.closest('a');
  if (!a) return;
  const href = a.getAttribute('href') || '';
  if (!href.startsWith('/')) return;
  e.preventDefault();
  path = href;
  render(board.request('GET', path, ''));
});

document.getElementById('reset').onclick = () => location.reload();

await init();
board = new Board();
board.sign_in('eric');
document.getElementById('load').remove();
render(board.request('GET', '/', ''));
