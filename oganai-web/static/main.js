async function fetchJson(path) {
  const res = await fetch(path);
  return res.json();
}

async function refresh() {
  const db = encodeURIComponent(document.getElementById('dbpath').value);
  document.getElementById('rules').textContent = 'Loading...';
  const r = await fetchJson(`/api/rules?db=${db}`);
  document.getElementById('rules').textContent = JSON.stringify(r.data, null, 2);

  document.getElementById('propose').textContent = 'Loading...';
  const p = await fetchJson(`/api/propose?db=${db}`);
  document.getElementById('propose').textContent = JSON.stringify(p.data, null, 2);

  document.getElementById('dedup').textContent = 'Loading...';
  const d = await fetchJson(`/api/dedup?db=${db}`);
  document.getElementById('dedup').textContent = JSON.stringify(d.data, null, 2);

  document.getElementById('dormant').textContent = 'Loading...';
  const dm = await fetchJson(`/api/dormant?db=${db}&days=180&limit=20`);
  document.getElementById('dormant').textContent = JSON.stringify(dm.data, null, 2);
}

window.addEventListener('load', () => {
  document.getElementById('refresh').addEventListener('click', refresh);
});
