#!/usr/bin/env python3
"""Optional development-only local Florence-2 adapter. NOT part of standalone runtime.
Requires torch, transformers, pillow, timm, einops. Download the model once; use --offline after.
"""
import argparse, base64, io, json
from http.server import BaseHTTPRequestHandler, HTTPServer

def main():
 p=argparse.ArgumentParser(description=__doc__);p.add_argument('--port',type=int,default=8001);p.add_argument('--model',default='microsoft/Florence-2-base');p.add_argument('--revision',required=True,help='Pin a reviewed upstream commit (remote model code is executed)');p.add_argument('--offline',action='store_true');a=p.parse_args()
 from PIL import Image
 from transformers import AutoModelForCausalLM, AutoProcessor
 import torch
 model=AutoModelForCausalLM.from_pretrained(a.model,revision=a.revision,trust_remote_code=True,local_files_only=a.offline,attn_implementation='eager').eval().to('cpu')
 processor=AutoProcessor.from_pretrained(a.model,revision=a.revision,trust_remote_code=True,local_files_only=a.offline)
 class Handler(BaseHTTPRequestHandler):
  def do_POST(self):
   try:
    if self.path!='/v1/chat/completions':raise ValueError('Invalid endpoint')
    n=int(self.headers.get('Content-Length','0'))
    if n<1 or n>10*1024*1024:raise ValueError('Request size')
    v=json.loads(self.rfile.read(n));items=v['messages'][0]['content'];uri=next(x['image_url']['url'] for x in items if x['type']=='image_url');im=Image.open(io.BytesIO(base64.b64decode(uri.split(',',1)[1],validate=True))).convert('RGB');im.thumbnail((768,768))
    task='<MORE_DETAILED_CAPTION>';inputs=processor(text=task,images=im,return_tensors='pt')
    with torch.inference_mode():ids=model.generate(**inputs,max_new_tokens=128,num_beams=1,do_sample=False)
    text=processor.batch_decode(ids,skip_special_tokens=False)[0];parsed=processor.post_process_generation(text,task=task,image_size=im.size)
    data={'choices':[{'message':{'content':str(parsed.get(task,text))}}]};code=200
   except Exception as e:data={'error':str(e)};code=400
   out=json.dumps(data).encode();self.send_response(code);self.send_header('Content-Type','application/json');self.send_header('Content-Length',str(len(out)));self.end_headers();self.wfile.write(out)
 print(f'Florence adapter listening on 127.0.0.1:{a.port}');HTTPServer(('127.0.0.1',a.port),Handler).serve_forever()
if __name__=='__main__':main()
