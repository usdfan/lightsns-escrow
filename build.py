"""Create and independently verify the official LSMOD3 installable package."""
from pathlib import Path
import hashlib, io, json, struct, subprocess, tarfile, shutil

ROOT=Path(__file__).resolve().parent
def zstd(data, decompress=False):
    operation='zstdDecompressSync' if decompress else 'zstdCompressSync'
    return subprocess.run(['node','-e',"const f=require('fs'),z=require('zlib');process.stdout.write(z."+operation+"(f.readFileSync(0)));"],input=data,capture_output=True,check=True).stdout
def main():
    # Icon originals must stay identical to the pinned, downloaded Lucide assets.
    icon_root=ROOT/'frontend/icons'
    sources=json.loads((icon_root/'SOURCES.json').read_text(encoding='utf-8-sig'))
    revision=sources['revision']
    assert len(revision)==40 and all(c in '0123456789abcdef' for c in revision)
    expected={entry['file'] for entry in sources['files']}
    assert {p.name for p in icon_root.glob('*.svg')}==expected
    for entry in sources['files']:
        assert entry['source']==f"https://raw.githubusercontent.com/lucide-icons/lucide/{revision}/icons/{entry['file']}"
        assert hashlib.sha256((icon_root/entry['file']).read_bytes()).hexdigest()==entry['sha256']
    assert hashlib.sha256((icon_root/'LICENSE.txt').read_bytes()).hexdigest()==sources['license_sha256']
    wasm=ROOT/'target/wasm32-wasip2/release/lightsns_escrow.wasm'
    if not wasm.is_file():raise FileNotFoundError('Compile the WASI P2 release component before packaging')
    (ROOT/'backend').mkdir(exist_ok=True)
    shutil.copyfile(wasm,ROOT/'backend/module.wasm')
    shutil.copyfile(ROOT/'frontend/module.css',ROOT/'frontend/admin.css')
    manifest=json.loads((ROOT/'manifest.json').read_text(encoding='utf-8'))
    update=json.loads((ROOT/'catalog/update.json').read_text(encoding='utf-8'))
    assert update=={'repo':'usdfan/lightsns-escrow'}
    assert manifest['catalog']['author-uri']=='https://github.com/'+update['repo']
    files=['manifest.json','backend/module.wasm','catalog/update.json','LICENSE','THIRD_PARTY_NOTICES.md']+[str(p.relative_to(ROOT)).replace('\\','/') for p in (ROOT/'frontend').rglob('*') if p.is_file()]
    files=sorted(files)
    buffer=io.BytesIO()
    with tarfile.open(fileobj=buffer,mode='w',format=tarfile.USTAR_FORMAT) as archive:
        for name in files:
            data=(ROOT/name).read_bytes();info=tarfile.TarInfo(name);info.mode=0o644;info.size=len(data);info.mtime=0;archive.addfile(info,io.BytesIO(data))
    compressed=zstd(buffer.getvalue())
    package=b'LSMOD3\0\0'+struct.pack('>HHQ',3,0,len(compressed))+hashlib.sha256(compressed).digest()+compressed
    target=ROOT/'dist'/f"{manifest['module']['id']}-{manifest['module']['version']}.lsmod"
    target.parent.mkdir(exist_ok=True);target.write_bytes(package)
    assert package[:8]==b'LSMOD3\0\0' and struct.unpack('>HHQ',package[8:20])==(3,0,len(package)-52)
    assert hashlib.sha256(package[52:]).digest()==package[20:52]
    with tarfile.open(fileobj=io.BytesIO(zstd(package[52:],True)),mode='r:') as archive:
        assert archive.getnames()==files
        assert archive.extractfile('backend/module.wasm').read()[:8]==b'\0asm\x0d\0\x01\0'
        assert json.loads(archive.extractfile('manifest.json').read())['catalog']['page-route']['platform']=='any'
        assert json.loads(archive.extractfile('catalog/update.json').read())==update
    checksum=hashlib.sha256(package).hexdigest()
    target.with_suffix('.lsmod.sha256').write_text(checksum+'  '+target.name+'\n',encoding='ascii')
    print(target.name,len(package),'bytes; verified WASI P2, envelope, SHA-256, tar members')
    print('SHA-256',checksum)
if __name__=='__main__':main()
