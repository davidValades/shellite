import test from 'node:test'
import assert from 'node:assert/strict'
import {DatabaseSync} from 'node:sqlite'
import {readFileSync} from 'node:fs'
import worker from './worker.mjs'
const sql = file => readFileSync(new URL(file,import.meta.url),'utf8')
const db = new DatabaseSync(':memory:')
db.exec(sql('schema.sql'))
const env = {DB:{prepare(q){
  const stmt=db.prepare(q)
  return {bind:(...args)=>({run:()=>stmt.run(...args)}),run:()=>stmt.run()}
}}}
const example={key:crypto.randomUUID(),version:'0.3.7',taskbar:true,widgets:false,dialogs:true}
async function send(data){
  const body=JSON.stringify(data)
  return (await worker.fetch(new Request('https://localhost/v1',{method:'POST',body,
    headers:{'content-type':'application/json','content-length':String(body.length)}}),env)).status
}
const all=()=>db.prepare('SELECT * FROM reports').all()
test('rejects extra fields, partial performance data and invalid types',async()=>{
  for(const x of [{path:'test'},{ram:12},{version:['1.0.0']},{key:'invalid'},{crash:'true'},{erase:true}]){
    assert.equal(await send({...example,...x}),400)
  }
  assert.equal(all().length,0)
})
test('one row per UTC day, pseudonymous, optional metrics absent',async()=>{
  assert.equal(await send(example),204)
  assert.equal(await send(example),204)
  assert.equal(all().length,1)
  assert.equal(all()[0].cpu,null)
  assert.equal(all()[0].crash,null)
  assert.notEqual(all()[0].id,example.key)
})
test('version change, feature counts, deletion limited to one installation, expiration',async()=>{
  db.exec("UPDATE reports SET day=date('now','-7 days')")
  assert.equal(await send({...example,version:'0.3.8',win11:true,cpu:5,ram:33,crash:false}),204)
  assert.equal(await send({...example,key:crypto.randomUUID()}),204)
  const rows=db.prepare(sql('summary.sql')).all()
  assert.equal(rows.find(r=>r.label==='Cambiaron de versión').n,1)
  assert.equal(rows.find(r=>r.label==='Barra').n,2)
  assert.equal(await send({key:example.key,erase:true}),204)
  assert.equal(all().length,1)
  db.exec("UPDATE reports SET day=date('now','-90 days')")
  await worker.scheduled(null,env)
  assert.equal(all().length,0)
})
