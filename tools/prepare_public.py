"""Create a reviewed, allowlisted source import for browser-only GitHub publishing."""
from pathlib import Path
import hashlib, re, zipfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / '.publish'
ROOT_FILES = ['AGENTS.md', '.gitignore', 'Cargo.toml', 'Cargo.lock', 'module.toml',
              'manifest.json', 'rust-toolchain.toml', 'build.py', 'README.md',
              'LICENSE', 'THIRD_PARTY_NOTICES.md', 'RELEASE_NOTES.md']
FILES = [ROOT / n for n in ROOT_FILES]
for name in ['src', 'wit', 'frontend', 'catalog', 'tests']:
    FILES += sorted(p for p in (ROOT / name).rglob('*') if p.is_file())
FILES += [ROOT / 'tools' / n for n in ['preview.cjs', 'admin-preview.cjs', 'preview-server.cjs', 'prepare_public.py']]

OUT.mkdir(exist_ok=True)
with zipfile.ZipFile(OUT / 'source-import.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for p in FILES:
        name = p.relative_to(ROOT).as_posix()
        assert not any(s.startswith('.') for s in p.relative_to(ROOT).parts if s != '.gitignore')
        assert not re.search(r'(?i)(test.accounts|password|credentials|\.pem$|\.key$|测试账号)', name)
        data = p.read_bytes()
        assert not re.search(rb'(gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{30,}|-----BEGIN (?:RSA |OPENSSH )?PRIVATE KEY-----)', data), name
        z.writestr(name, data)
sha = hashlib.sha256((OUT / 'source-import.zip').read_bytes()).hexdigest()
(OUT / 'source-import.sha256').write_text(sha + '  source-import.zip\n', encoding='ascii')
(OUT / 'source-files.txt').write_text('\n'.join(p.relative_to(ROOT).as_posix() for p in FILES) + '\n', encoding='utf-8')
print(f'Public source: {len(FILES)} reviewed files, SHA-256 {sha}')
print('No test accounts, cached documents, site configuration, screenshots, binaries or other modules included.')
with zipfile.ZipFile(OUT / 'lightsns-escrow-0.1.16-source.zip', 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for p in FILES + [ROOT / '.github/workflows/release.yml']:
        z.writestr(p.relative_to(ROOT).as_posix(), p.read_bytes())
print('Complete public source archive includes the GitHub release workflow.')
