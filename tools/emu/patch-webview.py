# Repackages the AOSP WebView 83 APK (com.android.webview) as com.android.chrome so it can replace the
# system Chrome on an API 24 google_apis emulator image. Usage: patch-webview.py in.apk out-unsigned.apk
import zipfile,struct,sys
src,dst=sys.argv[1],sys.argv[2]
old="com.android.webview"; new="com.android.chrome"
zin=zipfile.ZipFile(src)
m=bytearray(zin.read("AndroidManifest.xml"))
# UTF-16 pool: u16 length, chars, u16 0
o=struct.pack("<H",len(old))+old.encode("utf-16le")
n=struct.pack("<H",len(new))+new.encode("utf-16le")+b"\0\0"
n=n+b"\0"*(len(o)+2-len(n)-0)
cnt=0
i=m.find(o)
while i!=-1:
    seg=struct.pack("<H",len(new))+new.encode("utf-16le")+b"\0\0"
    seg=seg+b"\0"*(len(o)+2-len(seg))
    m[i:i+len(o)+2]=seg; cnt+=1
    i=m.find(o,i+1)
print("utf16 replaced",cnt)
if cnt==0:
    ob=old.encode(); i=m.find(ob); print("utf8 pos",i, m[i-2:i])
    seg=bytes([len(new),len(new)])+new.encode()+b"\0"; 
    j=i-2; assert m[j]==len(old)
    m[j:j+len(old)+3]=seg+b"\0"*(len(old)+3-len(seg)); cnt=1
zout=zipfile.ZipFile(dst,"w")
for it in zin.infolist():
    if it.filename.startswith("META-INF/"): continue
    data=zin.read(it.filename)
    if it.filename=="AndroidManifest.xml": data=m
    if it.filename=="resources.arsc":
        a=bytearray(data); oo=old.encode("utf-16le"); k=a.find(oo); c=0
        while k!=-1:
            a[k:k+128*2]=(new.encode("utf-16le")+b"\0"*(128*2))[:128*2]; c+=1; k=a.find(oo,k+1)
        print("arsc pkg names patched",c); data=a
    # WebView memory-maps assets/*.dat|bin and the libs: they must stay uncompressed.
    ct=zipfile.ZIP_STORED if it.filename in("AndroidManifest.xml","resources.arsc") or it.filename.startswith(("assets/","lib/")) else zipfile.ZIP_DEFLATED
    zout.writestr(it.filename,bytes(data),compress_type=ct)
zout.close()


