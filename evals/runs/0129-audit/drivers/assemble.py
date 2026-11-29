import json, os, re, shutil, hashlib, glob
W='<after>'
E=W+'/target/0129-eval'
R=W+'/evals/runs'
PLAN_NEW='63cda3191c703f4efeee0971edefa0181eeff3e61e310b22baa9056c47f71136'
PLAN_OLD='158378cf639f288bc192f6b7469a19ef00ad158f0a6444ed1e2e1afa7209b0cc'
def san(t):
    for a,b in [(E+'/before','<before>'),(E,'<scratch>'),(W,'<after>'),('<mise>','<mise>'),('<home>','<home>'),('<user>','<user>')]:
        t=t.replace(a,b)
    return t
def sha(p): return hashlib.sha256(open(p,'rb').read()).hexdigest()
def w(path,text):
    os.makedirs(os.path.dirname(path),exist_ok=True)
    open(path,'w').write(text)
def manifest(d,extra):
    m={'plan':'0129-work-width','planSha256':PLAN_NEW,'planSha256AtStart':PLAN_OLD,'baseRevision':'39f7fbfb5f0976fa2dfc7f6b3a6165fa7ced861c'}
    m.update(extra)
    w(f'{R}/{d}/manifest.json',json.dumps(m,indent=1)+'\n')

# commands.tsv
rows=[san(l) for l in open(E+'/commands.tsv').read().splitlines()]
audit=R+'/0129-audit'
w(audit+'/commands.tsv','\n'.join(rows)+'\n')

# logs index (removed raw logs)
idx=[]
for p in sorted(glob.glob(E+'/logs/*')):
    idx.append({'name':os.path.basename(p),'bytes':os.path.getsize(p),'sha256':sha(p)})
# fault summary
def exitof(name):
    p=f'{E}/logs/{name}.exit'
    if not os.path.exists(p): return None
    m=re.search(r'exit=(\S+)',open(p).read()); return m.group(1)
faults={}
for l in rows:
    c=l.split('\t'); n=c[0]
    m=re.match(r'fault-(none|F\w+?)-(.+)$',n)
    if not m: continue
    faults.setdefault(m.group(1),[]).append({'run':n,'exit':c[6].replace('exit=',''),'wallSeconds':c[9].replace('wall_s=','')})
patches={}
for p in sorted(glob.glob(W+'/evals/experiments/work-width/faults/*.patch')):
    patches[os.path.basename(p)[:-6]]=sha(p)
pat=re.compile(r'FAILED|panicked|^✖|Missing expected|AssertionError|left:|right:|Invalid safety|invalid value|assertion|FAIL |×')
exc=[]
for p in sorted(glob.glob(E+'/logs/fault-*.log')):
    t=open(p,errors='replace').read()
    ls=[san(x)[:240] for x in t.splitlines() if pat.search(x)][:14]
    if ls: exc.append('== '+os.path.basename(p)+'\n'+'\n'.join(ls))
w(R+'/0129-faults/excerpts.txt','\n\n'.join(exc)+'\n')
shutil.copy(W+'/evals/experiments/work-width/faults/F9.patch',R+'/0129-faults/F9.patch') if False else None
manifest('0129-faults',{'patchSha256':patches,'runs':faults,'note':'faults applied to a scratch copy only; sources restored and compared byte for byte after each run; detector run names carry the suffix of the rerun they belong to (r2: TS faults after rebuilding native and Wasm from restored source; r3: R8 filter; r4: after the plan 63cda319 corrections)'})
w(R+'/0129-faults/restore.txt',san(open(E+'/fault-restore.txt').read()))
# red
red=san(open(W+'/target/0129-stage-t/red.md').read())
w(R+'/0129-red/red.md',red)
for c in ['correction-0001-safety-work-existing-test.md','correction-0002-evaluation-findings.md']:
    w(R+'/0129-red/'+c,san(open(W+'/target/0129-stage-t/'+c).read()))
w(R+'/0129-red/green.md',san(open(W+'/target/0129-stage-i/green.md').read()))
manifest('0129-red',{'files':['red.md','green.md','correction-0001-safety-work-existing-test.md','correction-0002-evaluation-findings.md'],'frozenEntries':len(open(W+'/target/0129-stage-t/frozen.txt').read().splitlines())})
# tlc
t=json.load(open(E+'/runs/0129-tlc/results.json'))
manifest('0129-tlc',{'tool':'TLC 1.7.4 revision 5a47802b','jarSha256':t['jarSha256'],'workers':1,'results':t['results'],'removed':'tlc.log and metadir of the three cases (digests in results)'})
# release
r=json.load(open(E+'/runs/0129-release/results.json'))
rel={k:(v if not (isinstance(v,dict) and 'raw' in v) else {kk:vv for kk,vv in v.items()}) for k,v in r.items()}
manifest('0129-release',{'results':rel})
# paths
c=json.load(open(E+'/runs/0129-paths/compare.json'))
files=[]
for n in ['before.json','after.json','compare.json','compare-defective.json']:
    p=E+'/runs/0129-paths/'+n; files.append({'name':n,'bytes':os.path.getsize(p),'sha256':sha(p)})
shutil.copy(E+'/runs/0129-paths/compare.json',R+'/0129-paths/compare.json') if os.path.isdir(R+'/0129-paths') else (os.makedirs(R+'/0129-paths'),shutil.copy(E+'/runs/0129-paths/compare.json',R+'/0129-paths/compare.json'))
manifest('0129-paths',{'driver':'evals/experiments/call-depth/paths-0120.ts','compare':'evals/experiments/work-width/compare-paths.ts','inputs':['fixtures/nesting-chains/cases.json','fixtures/nesting-chains/cases-0075.json','fixtures/call-depth/cases-0119.json','fixtures/call-depth/cases-0120.json','fixtures/nesting-chains/quint'],'summary':{k:c[k] for k in ['cases','cells','compared','presentInBefore','differences']},'selfChecks':{'defectiveAfter':'exit 1, 1 difference (wire of alternating-38 v1 rust-native)','emptyInput':'exit 1, refused'},'removedFiles':files})
# temporal parity
tp=json.load(open(E+'/runs/0129-temporal-parity/result.json'))
tm=json.load(open(E+'/runs/0129-temporal-parity/manifest.json'))
manifest('0129-temporal-parity',{'cases':tp['cases'],'commands':tp['commands'],'byteComparisons':tp['byteComparisons'],'byteDifferences':len(tp['byteDifferences']),'resultSha256':sha(E+'/runs/0129-temporal-parity/result.json'),'resultBytes':os.path.getsize(E+'/runs/0129-temporal-parity/result.json'),'limits':tm['limits']})
# corpus
cs=json.load(open(R+'/0129-corpus-summary/result.json'))
nf=len(os.listdir(E+'/runs/0129-corpus')); nb=sum(os.path.getsize(E+'/runs/0129-corpus/'+f) for f in os.listdir(E+'/runs/0129-corpus'))
manifest('0129-corpus',{'comparisons':cs['comparisons'],'byteComparisons':cs['byteComparisons'],'byteDifferences':cs['byteDifferences'],'removedFiles':nf,'removedBytes':nb,'java':'temurin 21.0.11','tla2toolsSha256':sha(E+'/tools/tla2tools.jar'),'apalacheArchive':'0.62.4 (provenance hash only)'})
# kernel
km=json.load(open(E+'/runs/0129-kernel-r2/manifest.json'))
os.makedirs(R+'/0129-kernel',exist_ok=True)
shutil.copy(E+'/benchmarks-rs.diff',R+'/0129-kernel/benchmarks-rs.diff')
shutil.copy(E+'/kernel-assert.patch',R+'/0129-kernel/kernel-driver-copy.diff')
sm=json.load(open(R+'/0129-kernel-summary/result.json'))
tsv='name\tbeforeNs\tafterNs\tratio\n'+''.join(f"{x['name']}\t{x['beforeNs']:.1f}\t{x['afterNs']:.1f}\t{x['ratio']:.4f}\n" for x in sm['records'])
w(R+'/0129-kernel/summary.tsv',tsv)
kfiles=sum(len(fs) for _,_,fs in os.walk(E+'/runs/0129-kernel-r2')); kbytes=sum(os.path.getsize(os.path.join(a,f)) for a,_,fs in os.walk(E+'/runs/0129-kernel-r2') for f in fs)
manifest('0129-kernel',{'run':'0129-kernel-r2 (the first attempt 0129-kernel failed at once: the binary-name argument was missing; no output)','metadata':km['metadata'],'benchSha256Before':km['metadata'][0]['benchSha256'],'benchSha256After':km['metadata'][1]['benchSha256'],'benchmarksRsDiffSha256':sha(E+'/benchmarks-rs.diff'),'driverCopyDiffSha256':sha(E+'/kernel-assert.patch'),'inputSha256':km['inputSha256'],'sampleSize':20,'warmupMs':500,'measurementMs':1000,'order':km['order'],'cpu':km['cpu'],'loadPrecondition':'1-minute load below 7 (15 logical cores minus 8) before the run','loadBefore1_5_15':'6.51 6.15 8.20','loadAfter1_5_15':'4.23 5.50 7.69','ratioMin':min(x['ratio'] for x in sm['records']),'ratioMax':max(x['ratio'] for x in sm['records']),'functionsAtOrAbove1.10':0,'recheck':'not triggered','removedFiles':kfiles,'removedBytes':kbytes})
# plan sidecars for tool-made runs
for d in ['0129-kernel-summary','0129-corpus-summary','0129-safety','0129-usable','0129-evaluate','0129-loop-development','0129-loop-confirmation']:
    w(f'{R}/{d}/plan.json',json.dumps({'plan':'0129-work-width','planSha256':PLAN_NEW,'planSha256AtStart':PLAN_OLD},indent=1)+'\n')
# audit reduced + README
w(audit+'/reduced.json',json.dumps({'removedLogs':idx,'note':'raw logs, Criterion samples, per-cell dumps and TLC logs stay outside the repository; their sizes and digests are listed here'},indent=1)+'\n')
shutil.copy(E+'/frozen-check.sh',audit+'/frozen-check.sh') if False else None
shutil.copy(E+'/run.py',audit+'/run.py'); 
open(audit+'/run.py','w').write(san(open(audit+'/run.py').read()))
for n in ['R.sh','abba.sh','fault-run.sh','fault-all.sh','fault-ts.sh','fault-v2.sh','fault-r8.sh','suite.sh','suite2.sh','build1.sh','frozen-check.sh','assemble.py']:
    if os.path.exists(f'{E}/{n}'): w(f'{audit}/drivers/{n}',san(open(f'{E}/{n}').read()))
