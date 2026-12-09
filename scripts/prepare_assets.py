#!/usr/bin/env python3
"""Build-time asset acquisition only. The shipped app does not use Python."""
import argparse, hashlib, json, os, pathlib, shutil, urllib.request
ROOT=pathlib.Path(__file__).resolve().parents[1]/'assets'
MODELS=ROOT/'models'; BIN=ROOT/'bin'
BASE='https://huggingface.co/upshift/siglip2-base-patch16-224-onnx/resolve/main/'
SOURCES={
 'models/vision_model.onnx':BASE+'vision_model.onnx',
 'models/vision_model.onnx_data':BASE+'vision_model.onnx_data',
 'models/text_model.onnx':BASE+'text_model.onnx',
 'models/text_model.onnx_data':BASE+'text_model.onnx_data',
 'models/tokenizer.json':BASE+'tokenizer.json',
 'models/yunet.onnx':'https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_detection_yunet/face_detection_yunet_2023mar.onnx',
 'models/sface.onnx':'https://media.githubusercontent.com/media/opencv/opencv_zoo/main/models/face_recognition_sface/face_recognition_sface_2021dec.onnx',
}
def sha(p):
 h=hashlib.sha256()
 with p.open('rb') as f:
  for b in iter(lambda:f.read(1024*1024),b''): h.update(b)
 return h.hexdigest()
def download(url,p):
 if p.exists() and p.stat().st_size>256: print('Present',p); return
 t=p.with_suffix(p.suffix+'.part');p.parent.mkdir(parents=True,exist_ok=True)
 print('Download',url,flush=True)
 with urllib.request.urlopen(url,timeout=90) as r,t.open('wb') as f:shutil.copyfileobj(r,f,1024*1024)
 if t.stat().st_size<256:raise RuntimeError(f'Invalid/short asset: {p}')
 t.replace(p)
def copy(src,dst):
 src=pathlib.Path(src).resolve();dst.parent.mkdir(parents=True,exist_ok=True)
 if src!=dst.resolve():shutil.copy2(src,dst)
 if os.name!='nt' and dst.parent==BIN:dst.chmod(0o755)
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--models',action='store_true');p.add_argument('--ffmpeg');p.add_argument('--ffprobe');p.add_argument('--ort-lib');p.add_argument('--llama-cli');p.add_argument('--smolvlm');p.add_argument('--mmproj');p.add_argument('--extra-bin',action='append',default=[]);p.add_argument('--int8',action='store_true',help='Quantize SigLIP ONNX weights offline at build time (requires onnxruntime, onnx)');a=p.parse_args();MODELS.mkdir(parents=True,exist_ok=True);BIN.mkdir(parents=True,exist_ok=True)
 if a.models:
  for n,u in SOURCES.items():download(u,ROOT/n)
 if a.int8:
  from onnxruntime.quantization import quantize_dynamic, QuantType
  for name in ['vision_model','text_model']:
   src=MODELS/(name+'.onnx');dst=MODELS/(name+'.int8.onnx');quantize_dynamic(str(src),str(dst),weight_type=QuantType.QInt8,op_types_to_quantize=['MatMul','Gemm']);src.rename(MODELS/(name+'.fp32.backup'));dst.rename(src)
  print('Validate INT8 outputs against FP32 before shipping; original external data is retained.')
 suffix='.exe' if os.name=='nt' else ''
 for src,name in [(a.ffmpeg,'ffmpeg'+suffix),(a.ffprobe,'ffprobe'+suffix),(a.llama_cli,'llama-mtmd-cli'+suffix)]:
  if src:copy(src,BIN/name)
 if a.ort_lib:copy(a.ort_lib,BIN/('onnxruntime.dll' if os.name=='nt' else 'libonnxruntime.dylib' if os.uname().sysname=='Darwin' else 'libonnxruntime.so'))
 for src in a.extra_bin:copy(src,BIN/pathlib.Path(src).name)
 for src,name in [(a.smolvlm,'smolvlm.gguf'),(a.mmproj,'smolvlm-mmproj.gguf')]:
  if src:copy(src,MODELS/name)
 manifest=[]
 for f in sorted(ROOT.rglob('*')):
  if f.is_file() and f.name not in ('README.md','manifest.json','.gitkeep') and not f.name.endswith('.part'):
   n=f.relative_to(ROOT).as_posix();manifest.append({'path':n,'bytes':f.stat().st_size,'sha256':sha(f),'source':SOURCES.get(n,'provided by packager')})
 (ROOT/'manifest.json').write_text(json.dumps(manifest,indent=2)+'\n');print('Prepared',len(manifest),'assets. Review licenses and manifest before release.')
if __name__=='__main__':main()
