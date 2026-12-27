import json,subprocess,sys,os,glob,re
# Licence texts of every library that ends up in the program.
def libs(d,pkg,feat=[]):
    m=json.loads(subprocess.run(['cargo','metadata','--format-version','1','--filter-platform','x86_64-pc-windows-msvc'],cwd=d,capture_output=True,check=True).stdout)
    t={p['id']:p for p in m['packages']}; n={x['id']:x for x in m['resolve']['nodes']}
    root=[i for i,p in t.items() if p['name']==pkg][0]; seen=set(); st=[root]
    while st:
        i=st.pop()
        if i in seen: continue
        seen.add(i)
        for x in n[i]['deps']:
            if any(k['kind'] is None for k in x['dep_kinds']): st.append(x['pkg'])
    return [t[i] for i in seen if t[i]['source']]
allp={}
for d,p in zip(sys.argv[2::2],sys.argv[3::2]):
    for x in libs(d,p): allp[(x['name'],x['version'])]=x
texts={}
for k,p in sorted(allp.items()):
    dir=os.path.dirname(p['manifest_path']); fs=[f for f in sorted(os.listdir(dir)) if re.match(r'(?i)(licen[sc]e|copying|notice|unlicense)',f) and os.path.isfile(os.path.join(dir,f))]
    pick=[f for f in fs if re.search(r'(?i)mit',f)] or [f for f in fs if not re.search(r'(?i)apache',f)] or fs
    pick+= [f for f in fs if re.match(r'(?i)notice',f) and f not in pick]
    t='\n'.join(open(os.path.join(dir,f),encoding='utf8',errors='replace').read().strip().replace('\r\n','\n') for f in pick) or f"(no licence file in the package; licence: {p['license']}; {p['repository'] or ''}; authors: {', '.join(p['authors'])})"
    texts.setdefault(t,[]).append(f"{k[0]} {k[1]} ({p['license']})")
with open(sys.argv[1],'a',encoding='utf8') as f:
    f.write('\n\n=== Libraries inside the two programs ===\n')
    for t,n in texts.items(): f.write('\n--- '+', '.join(n)+'\n\n'+t+'\n')
print(len(allp),'libs',len(texts),'texts', [k for k,p in allp.items() if not p['license']])
