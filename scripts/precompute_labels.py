#!/usr/bin/env python3
"""Optional build-time label embedding cache to omit the 1.13GB text tower at runtime.
Requires onnxruntime, numpy and tokenizers; never needed on the end-user machine.
"""
import argparse,json,pathlib,re
ROOT=pathlib.Path(__file__).resolve().parents[1]
def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--omit-text-tower',action='store_true',help='Remove text tower after successful caching; disables arbitrary natural-language embedding inference');a=p.parse_args()
 import numpy as np,onnxruntime as ort
 from tokenizers import Tokenizer
 m=ROOT/'assets/models';text=(ROOT/'src/ai.rs').read_text();labels=re.findall(r'"([^"\n]+)"',re.search(r'const LABELS:.*?=\s*&\[(.*?)\];',text,re.S).group(1));tok=Tokenizer.from_file(str(m/'tokenizer.json'));eos=tok.token_to_id('<eos>');pad=tok.token_to_id('<pad>');ids=[]
 for label in labels:
  v=tok.encode('a photo of '+label.lower(),add_special_tokens=False).ids[:63]+[eos];ids.append(v+[pad]*(64-len(v)))
 opts=ort.SessionOptions();opts.intra_op_num_threads=2;s=ort.InferenceSession(str(m/'text_model.onnx'),opts,providers=['CPUExecutionProvider']);out={}
 for i in range(0,len(labels),8):
  batch=np.asarray(ids[i:i+8],dtype=np.int64);v=s.run(None,{s.get_inputs()[0].name:batch})[0];v=v/np.maximum(np.linalg.norm(v,axis=1,keepdims=True),1e-9)
  for label,vector in zip(labels[i:i+8],v):out[label]=vector.tolist()
 assert len(out)==len(labels) and all(len(v)==768 for v in out.values());(m/'labels.json').write_text(json.dumps(out,separators=(',',':')));print('Cached',len(out),'labels')
 if a.omit_text_tower:
  for n in ['text_model.onnx','text_model.onnx_data','text_model.fp32.backup','tokenizer.json']:
   (m/n).unlink(missing_ok=True)
  print('Removed text tower; rerun prepare_assets.py without --models to refresh manifest.')
if __name__=='__main__':main()
