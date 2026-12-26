# cases.py SEED COUNT: writes made-up calls of the tools, one JSON object a line.
import random, json, sys
r=random.Random(int(sys.argv[1])); N=int(sys.argv[2])
F=['odd/nonl','odd/abc','odd/zero','odd/blank','odd/nul','odd/badutf','odd/uni','odd/crlf','odd/rand','odd/nums','odd/long','../latenul','odd/dups','odd/pages','README.md']
W=['foo','bar','é','a','b','o','x','fn','1','K','s','k','—','ß','Ü','line','zz','.',' ','-','_']
def atom(e,d=0):
    k=r.random()
    if k<.42: return r.choice(W).replace('.','\\.')
    if k<.5: return '.'
    if k<.66: return r.choice(['[a-f]','[^a]','[0-9]','[[:space:]]','[[:alpha:]_]','[^[:alnum:]]','[[:upper:]]','[]x]','[^]é]','[é—]','[a\\.]','[-a]','[[:punct:]]','[[:digit:].]'])
    if k<.76: return r.choice(['\\w','\\W','\\s','\\S','\\b','\\<','\\>','\\B'])
    if k<.8: return r.choice(['\\.','\\*','\\/','\\[','\\-','\\$','\\^','"'])
    if d<2:
        i=rx(e,d+1); return '('+i+')' if e else '\\('+i+'\\)'
    return r.choice(W[:6])
def rx(e,d=0):
    s=''
    if r.random()<.12: s+='^'
    for _ in range(r.randint(1,4 if d==0 else 2)):
        s+=atom(e,d)
        k=r.random()
        if k<.3: s+=r.choice(['*','+','?','{2}','{1,}','{,2}','{0,3}'] if e else ['*','\\+','\\?','\\{2\\}','\\{1,3\\}'])
        if r.random()<.03: s+='*'
    if r.random()<.1: s+='$'
    if r.random()<.15: s+=('|' if e else '\\|')+rx(e,d+1) if d<2 else ''
    return s
def grep():
    a=[]; e=r.random()<.5
    if e: a.append('-E')
    if r.random()<.1: a=['-F']
    for o,p in [('-n',.6),('-i',.2),('-v',.12),('-c',.08),('-l',.05),('-o',.2),('-w',.08),('-x',.04),('-h',.05),('-H',.08),('-a',.08),('-I',.04),('-q',.02),('-s',.02)]:
        if r.random()<p: a.append(o)
    if r.random()<.25: a+=[r.choice(['-A','-B','-C'])+str(r.randint(0,4))]
    if r.random()<.1: a+=['-m',str(r.randint(1,5))]
    p=rx(e) if '-F' not in a else r.choice(W)+r.choice(W)
    if r.random()<.05: p+='\n'+r.choice(W)
    a+=(['-e',p] if r.random()<.2 or p.startswith('-') else [p])
    if r.random()<.05: a+=['-e',rx(e)]
    k=r.random()
    if k<.2: return a,r.choice(F)
    if k<.3: return a+['-r'],None
    if k<.45: return a+['-rn' if r.random()<.5 else '-r',r.choice(['odd','odd/','.','odd/sub','odd README.md'])],None
    return a+[r.choice(F) for _ in range(r.choice([1,1,1,2,3]))],None
def sed():
    e=r.random()<.3; a=['-E'] if e else []
    if r.random()<.5: a.append('-n')
    ad=lambda: r.choice([str(r.randint(1,9)),str(r.randint(1,2500)),'$','/'+rx(e).replace('/','x')+'/'])
    c=[]
    for _ in range(r.choice([1,1,1,2,3])):
        s=r.choice(['',ad(),ad()+','+r.choice([ad(),'+%d'%r.randint(0,5)]),'%d,%d'%(r.randint(1,30),r.randint(1,60))])
        if r.random()<.08: s+='!'
        k=r.random()
        if k<.4: s+='p'
        elif k<.5: s+='d'
        elif k<.55: s+='='
        elif k<.6 and ',' not in s: s+='q'
        else:
            rep=''.join(r.choice(['X','&','\\1','<','\\n','é','','\\&','\\2',' ','\\/','\\t']) for _ in range(r.randint(0,3)))
            s+='s/'+rx(e).replace('/','x')+'/'+rep+'/'+r.choice(['','g','g','p','gp','2','I','gI','3g','w'])
        c.append(s)
    a.append(r.choice(['; ',';','\n']).join(c))
    return (a,r.choice(F)) if r.random()<.4 else (a+[r.choice(F) for _ in range(r.choice([1,1,2,3]))],None)
def num(): return str(r.choice([1,1,2,3,5,10,20,200,1000,5000,70000]))
def simple(t):
    f=[r.choice(F) for _ in range(r.choice([1,1,2,3]))]; i=None
    if r.random()<.4: i=r.choice(F); f=r.choice([[],[],['-']])
    if t=='head': a=r.choice([['-'+num()],['-n',num()],['-n'+num()],['-c',num()],['-c'+num()],[],['-q','-n','2'],['-v','-n1']])
    elif t=='tail': a=r.choice([['-'+num()],['-n',num()],['-n','+'+num()],['-c',num()],['-c','+'+num()],['-n','-'+num()],[],['-q','-n2']])
    elif t=='wc': a=r.choice([['-l'],['-c'],['-lc'],['-cl'],['-l','-c'],[],['-w']])
    elif t=='cut': a=r.choice([['-c1-%s'%num()],['-c','%s-'%num()],['-c-7'],['-c3,1-2,9-12'],['-d ','-f2'],['-d','a','-f','1,3-'],['-f1'],['-d:','-f2-'],['-d.','-f-2','-s'],['-b2-4'],['-d','x','-f2,3,9']])
    elif t=='nl': a=r.choice([['-ba'],['-ba','-v',num()],[],['-b','a'],['-bt'],['-ba','-v5']])
    elif t=='uniq': a=r.choice([[],['-c'],['-d'],['-u'],['-cd']]); f=f[:1]
    elif t=='sort': a=r.choice([[],['-u'],['-n'],['-r'],['-rn'],['-nu'],['-ru'],['-nr'],['-n','-u','-r'],['-k2'],['-h']])
    elif t=='cat': a=r.choice([[],['-n'],['-n'],['-A']])
    return a+f,i
def ls():
    a=r.choice([[],['-l'],['-la'],['-a'],['-A'],['-1'],['-lh'],['-lt'],['-lS'],['-t'],['-ltr'],['-d'],['-ld'],['-lah'],['-S'],['-r'],['-lAh'],['-1t'],['-R']])
    return a+[r.choice(['.','odd','odd/','odd/sub','odd/link','odd/dirlink','odd/dirlink/','odd/broken','odd/abc','odd/zero','odd/empty','os','/etc','/usr/bin','/dev','odd/nope','/var/log','odd/with space','odd/noread'] ) for _ in range(r.choice([0,1,1,1,2,3]))],None
def find():
    a=[r.choice(['.','odd','odd/','os','odd/dirlink','odd/abc','image','/etc','odd/nope','odd//']) for _ in range(r.choice([0,1,1,1,2]))]
    for o in ['-maxdepth','-mindepth']:
        if r.random()<.25: a+=[o,str(r.randint(0,4))]
    def t(d=0):
        k=r.random()
        if k<.45: return ['-name',r.choice(['*.rs','*.md','a*','*o*','foo','*','?bc','[a-c]*','.*','*.[ch]','src','odd','.','*é*'])]
        if k<.6: return ['-type',r.choice('fdl')] if r.random()<.9 else ['-type','f,d']
        if k<.75: return ['-path',r.choice(['*/src/*','./odd','odd/*','*/target','*sub*','./*/*.rs'])]
        if k<.83: return [r.choice(['-not','!'])]+t(d)
        if k<.88: return ['-prune']
        if k<.92: return ['-print']
        return ['(']+e(d+1)+[')'] if d<2 else ['-type','f']
    def e(d=0):
        x=t(d)
        while r.random()<.45: x+=r.choice([[],[],['-o'],['-a']])+t(d)
        return x
    if r.random()<.85: a+=e()
    return a,None
for _ in range(N):
    t=r.choice(['grep']*8+['sed']*6+['head','tail','tail','wc','cut','nl','uniq','sort','sort','cat','ls','ls','find','find'])
    a,i={'grep':grep,'sed':sed,'ls':ls,'find':find}.get(t,lambda:simple(t))()
    if t=='grep' and a and a[-1]=='odd README.md': a=a[:-1]+['odd','README.md']
    if t=='ls' and any('nope' in x for x in a) and r.random()<.7: continue
    if '../latenul' in str(i): i='README.md'
    print(json.dumps({'t':t,'a':a,'i':i,'pipe':r.random()<.7}))
