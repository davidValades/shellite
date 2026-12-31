import {readFileSync,writeFileSync} from 'node:fs'
import {DatabaseSync} from 'node:sqlite'
const demo = process.argv[2] === '--demo'
function sample() {
  const db = new DatabaseSync(':memory:')
  db.exec(readFileSync('schema.sql','utf8'))
  for(let day=0;day<50;day++) for(let i=0;i<110-day;i++) {
    if((i+day)%5===0) continue
    db.prepare("INSERT INTO reports VALUES(date('now',?),?,?,?,?,?,?,?,?,?)")
      .run('-'+day+' days',String(i),i+day*4<83?'0.3.7':'0.3.6',1,i%2,+(i%7>0),i%4,44+i%12,+(i%101===0),1)
  }
  return db.prepare(readFileSync('summary.sql','utf8')).all()
}
const rows = demo ? sample() : JSON.parse(readFileSync(0,'utf8').replace(/^\uFEFF/,''))[0].results
const get = key => rows.filter(r=>r.metric===key)
const esc = s => String(s).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;')
const list = key => get(key).map(r=>'<div>'+esc(r.label)+'<b>'+esc(r.n??'—')+'</b></div>').join('')
const days=get('day').sort((a,b)=>a.label.localeCompare(b.label))
const top=Math.max(1,...days.map(r=>r.n))
const bars=Array.from({length:30},(_,i)=>{
 const date=new Date(Date.now()-(29-i)*86400000).toISOString().slice(0,10)
 const n=days.find(r=>r.label===date)?.n??0
 return '<i title="'+date+' · '+Number(n)+'" style="height:'+Math.max(1,n/top*100)+'%"></i>'
}).join('')
writeFileSync(demo?'demo.html':'panel.html',`<!doctype html><meta charset=utf-8><meta name=viewport content="width=device-width, initial-scale=1">
<title>Shellite · Estadísticas</title><style>
body{background:#0d121a;color:#ecf1fa;font:15px system-ui;max-width:980px;margin:5vh auto;padding:20px}
small,b{color:#74e9cf}h1{font-size:38px;letter-spacing:-1px;margin:12px 0}p{color:#acbbcc}
main,header{display:grid;grid-template-columns:repeat(auto-fit,minmax(210px,1fr));gap:14px}
section,header div{padding:20px;border:1px solid #293546;border-radius:20px;background:#161f2b}
section{margin-top:16px}div{line-height:2;color:#bac9d9}b{float:right}header b{float:none;display:block;font-size:30px}
article{display:flex;align-items:end;gap:5px;height:140px;padding:24px 0 8px}i{flex:1;background:linear-gradient(#72edd1,#337891);border-radius:5px}i:hover{background:white}
</style><small>SHELLITE / ${demo?'DEMOSTRACIÓN · DATOS SIMULADOS':'ESTADÍSTICAS PRIVADAS'} · ${new Date().toISOString().slice(0,10)}</small>
<h1>Instalaciones participantes</h1><p>Últimos 30 días · Solo instalaciones que enviaron datos. Hoy aún está en curso.</p>
<header>${list('total')}</header><section>Actividad diaria · máximo ${top}<article>${bars}</article>Hace 29 días <b>Hoy</b></section>
<main><section>Última versión${list('version')}</section><section>Funciones activadas${list('feature')}</section></main>
<section>Rendimiento, estabilidad y retorno${list('extra')}</section>
<p>Retorno por día UTC exacto desde la primera señal observada en la ventana de 90 días. Un cambio de versión incluye retrocesos.</p>`)
