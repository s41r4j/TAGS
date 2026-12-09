#!/usr/bin/env python3
"""Build a release package for the current OS/architecture. Python is build-time only."""
import argparse, pathlib, shutil, subprocess, sys, platform, zipfile, json, hashlib
ROOT=pathlib.Path(__file__).resolve().parents[1]
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--embed',action='store_true');p.add_argument('--core-only',action='store_true');p.add_argument('--skip-build',action='store_true');a=p.parse_args()
 assets=ROOT/'assets';suffix='.exe' if sys.platform=='win32' else ''
 required=['bin/ffmpeg'+suffix,'bin/ffprobe'+suffix]
 if not a.core_only:required+=['models/'+s for s in (['vision_model.onnx','yunet.onnx','sface.onnx']+([] if (assets/'models/labels.json').is_file() else ['text_model.onnx','tokenizer.json']))]+['bin/'+('onnxruntime.dll' if sys.platform=='win32' else 'libonnxruntime.dylib' if sys.platform=='darwin' else 'libonnxruntime.so')]
 missing=[s for s in required if not (assets/s).is_file()]
 if missing:sys.exit('Missing runtime assets: '+', '.join(missing)+'\nRun scripts/prepare_assets.py first. A source-only build may use cargo build directly.')
 if not a.skip_build:
  cmd=['cargo','build','--release'];features=[]
  if a.core_only:cmd+=['--no-default-features']
  if a.embed:features.append('embed-assets')
  if features:cmd+=['--features',','.join(features)]
  subprocess.run(cmd,cwd=ROOT,check=True)
 name='tags-'+platform.system().lower()+'-'+platform.machine().lower();dist=ROOT/'dist';out=dist/name;out.mkdir(parents=True,exist_ok=True)
 shutil.copy2(ROOT/'target/release'/('tags'+suffix),out/('tags'+suffix))
 if not a.embed:shutil.copytree(assets,out/'assets',dirs_exist_ok=True,ignore=shutil.ignore_patterns('.gitkeep','*.part','*.backup'))
 for f in ['README.md','THIRD_PARTY.md']:shutil.copy2(ROOT/f,out/f)
 shutil.copytree(ROOT/'docs',out/'docs',dirs_exist_ok=True)
 shutil.make_archive(str(dist/name),'zip',root_dir=dist,base_dir=name);print(dist/(name+'.zip'))
if __name__=='__main__':main()
