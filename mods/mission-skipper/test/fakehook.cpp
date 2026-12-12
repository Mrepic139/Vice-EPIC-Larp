// A fake ViceHook.dll: answers `flow` with the same text flow.cpp prints, from a tiny story.
#include <windows.h>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>
#include <map>
#include <set>
#include <vector>
#define X extern "C" __declspec(dllexport)
struct Node { int maxCode; int result; int listening; bool content; };
X std::map<uint32_t, Node>* g_active;
std::map<uint32_t, Node> act; std::set<uint32_t> fin, armed;
static uint8_t runner[64];
struct Ctl { int ticking, tryAgain, refuse, fault, dead, loading, stuck; void (*onWait)(); } ;
X Ctl ctl; Ctl ctl{1,0,0,0,0,0,0,nullptr};
X int passes, scans, nat; int passes, scans, nat; X char natLog[4096]; char natLog[4096];
X char lastPass[64]; char lastPass[64];
X void reset() { act = {{0xEA7EAE22,{0,0,1,true}},{0xCD5BE500,{0,0,0,true}},{0x11111111,{0,0,1,false}},{0x286E9662,{0,0,1,true}}}; fin={0x5C26B547,0x92396B93}; armed.clear(); ctl={1,0,0,0,0,0,0,nullptr}; passes=scans=nat=0; natLog[0]=lastPass[0]=0; }
X void addNode(uint32_t n,int maxCode){ act[n]={maxCode,0,1,true}; }
X int isActive(uint32_t n){ return (int)act.count(n); }
X int armedCount(){ return (int)armed.size(); }
static std::string H(uint64_t v){ char b[32]; snprintf(b,32,"0x%llX",(unsigned long long)v); return b; }
X int flowRun(const char* line, char* out, int cap) {
  std::string l=line,o; char verb[16]="",a[32]=""; unsigned code=0; sscanf(line,"%15s %31s %u",verb,a,&code);
  if(l=="arm clear"){armed.clear(); snprintf(out,cap,"no node armed"); return 1;}
  scans++; runner[0x20]=(uint8_t)ctl.ticking;
  o="program 0x550000000  runner type rec 0x5501A2B30 (hash 0xC9B96DA99E566EC4)  state rec 0x1  provider rec 0x2\n";
  o+="runner "+H((uint64_t)runner)+"  state 0x7FF612345678  active nodes "+std::to_string(act.size())+"  (runners: "+H((uint64_t)runner)+":"+std::to_string(act.size())+"; the biggest is used)";
  std::string v=verb; uint32_t n=strtoul(a,0,16); char b[64];
  if(v=="active"){ o+="\n"; for(auto&x:act){snprintf(b,64,"%08X ",x.first);o+=b;} }
  else if(v=="finished"){ o+="\nrunner 0x1  state 0x2  finished nodes "+std::to_string(fin.size())+"\n"; for(auto x:fin){snprintf(b,64,"%08X ",x);o+=b;} }
  else if(v=="guid"||v=="pass"){
    auto it=act.find(n); if(it==act.end()){o+="\nnode "+H(n)+" is not active";}
    else if(!it->second.content) o+="\nnot a content node: its behaviour 0x1 is 08D17348:T1";
    else { std::string d="node "+H(n)+"  content GUID 00112233445566778899AABBCCDDEEFF"+(n==0x92A00000?"":"  name unknown (only the chain to chapter 2 is known)")+"  type 0x35D4C724 (codes 0.."+std::to_string(it->second.maxCode)+")  behaviour 0x123  result "+std::to_string(it->second.result)+"  listening "+std::to_string(it->second.listening)+"  deferred 0x456";
      if(v=="guid") o+="\n"+d;
      else if(ctl.tryAgain>0){ctl.tryAgain--; o+="\nthe current script thread doesn't run the story program; try again";}
      else if(!ctl.ticking) o+="\nthe runner is paused (a mission is probably in progress): refused, nothing done";
      else if(ctl.refuse) o+="\nthe behaviour is not waiting for a result (node, result, listening or GUID): refused, nothing done";
      else if(ctl.fault) {passes++; o+="\n"+d+"\ncalling the result handler\nscript function 0x14823C faulted 0xC0000005: how far it got is unknown; check with flow guid / flow active (no extras sent)";}
      else { passes++; strcpy(lastPass,line); o+="\n"+d+"\ncalling the result handler 0x14823C with code 0\nthe handler returned. By its code it switched the content off\nnot sent: Discovery bit and stats-bus messages (the content name hash is unknown)"; if(!ctl.stuck){act.erase(n);fin.insert(n);} } } }
  else if(v=="arm"){ armed.insert(n); o+="\narmed: "+H(n)+"  (each is passed on the first frame...)"; }
  snprintf(out,cap,"%s",o.c_str()); return 1; }
X void scriptWait(DWORD ms){ if(ctl.onWait) ctl.onWait(); if(ms>20) Sleep(5);} 
static uint64_t id; static std::vector<uint64_t> args; static uint64_t ret[16];
X void nativeInit(uint64_t i){id=i;args.clear();} X void nativePush64(uint64_t c){args.push_back(c);} X BOOL nativeExists(uint64_t){return 1;}
X uint64_t* nativeCall(){ memset(ret,0,sizeof ret); nat++;
 if(id==0x6471F11FF69D8A77ull){ret[0]=7;ret[1]=9;} if(id==0x18AFB44582A4E077ull)ret[0]=ctl.dead&&args.size()==2&&args[0]==7; if(id==0x6F9A64F38E2B40A7ull)ret[0]=ctl.loading;
 if(id==0xF7049FB4CE6EA969ull||id==0xB3482A05B38622A2ull||id==0xD247C0815238CA93ull){char b[128];snprintf(b,128,"%016llX(%llX,%zu) ",(unsigned long long)id,(unsigned long long)args[0],args.size());strcat(natLog,b);} return ret;}
X uint32_t getGameVersion(){return 1794606036;}
