// Loads MissionSkipper.asi with a fake Kerosene and a fake ViceHook and presses its rows. `build.bat test` runs it.
#include <windows.h>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>
#include <filesystem>
#include <fstream>
#include "kerosene_addon.h"
namespace fs=std::filesystem;
struct Ctl { int ticking, tryAgain, refuse, fault, dead, loading, stuck; void (*onWait)(); };
struct Row{std::string label;KeroActionFn fn;void*user;KeroTextFn text;};
std::vector<std::vector<Row>> pages; std::vector<std::string> notes; KeroJobFn job; int fails;
void ck(bool ok,const char* w){printf("%s  %s\n",ok?"ok  ":"FAIL",w); if(!ok){fails++; for(auto&n:notes)printf("        note: %s\n",n.c_str());}}
Row* row(int p,const char* pre,int nth=0){for(auto&r:pages[p])if(r.label.rfind(pre,0)==0&&nth--==0)return&r;return nullptr;}
void press(int p,const char* l,int nth=0){Row*r=row(p,l,nth); if(!r){printf("FAIL  no row %s\n",l);fails++;return;} auto f=r->fn;auto u=r->user; f(u);}
void run(){ if(job){auto j=job;job=nullptr;j(nullptr);} }
bool note(const char* s){for(auto&n:notes)if(n.find(s)!=std::string::npos)return true;return false;}
int dirs(const fs::path&p){int n=0;if(fs::exists(p))for(auto&e:fs::directory_iterator(p)){(void)e;n++;}return n;}
std::string snap(const fs::path&p){std::string s;for(auto&e:fs::recursive_directory_iterator(p))if(e.is_regular_file()){std::ifstream f(e.path(),std::ios::binary);s+=fs::relative(e.path(),p).string()+"|"+std::string(std::istreambuf_iterator<char>(f),{});}return s;}
HMODULE vh; template<class T>T sym(const char*n){return reinterpret_cast<T>(GetProcAddress(vh,n));}
fs::path saves; int touches;
int main(int c,char**v){
 fs::path root=fs::absolute(v[1]); fs::path data=root/"data"/"7952987A"; saves=data/"saves"; fs::path bk=data/"mission-skip-backups";
 if(!fs::exists(saves)){ fs::create_directories(saves/"0009"/"SARC0015"/"v1"); for(int i=0;i<3;i++) std::ofstream(saves/"0009"/"SARC0015"/"v1"/std::to_string(i),std::ios::binary)<<std::string(50000+i,char('a'+i)); }  // made-up saves
 vh=LoadLibraryW((root/"mods"/"ViceHook.dll").c_str()); HMODULE ad=LoadLibraryA(v[2]); if(!vh||!ad){printf("load failed %lu\n",GetLastError());return 2;}
 auto reset=sym<void(*)()>("reset"); auto ctl=sym<Ctl*>("ctl"); auto passes=sym<int*>("passes"); auto isActive=sym<int(*)(uint32_t)>("isActive"); auto natLog=sym<char*>("natLog"); auto lastPass=sym<char*>("lastPass");
 static KeroseneApiV1 a{}; a.size=sizeof a;a.abi_major=1;a.abi_minor=1;
 a.menu_create=[](void*,const char*)->KeroMenu{pages.emplace_back();return (KeroMenu)pages.size();};
 a.menu_clear=[](void*,KeroMenu m)->int32_t{pages[m-1].clear();return 0;};
 a.add_action=[](void*,KeroMenu m,const char*l,const char*d,KeroActionFn f,void*u)->KeroItem{ if(strlen(d)>512||strlen(l)>96){printf("FAIL  text too long: %s\n",l);fails++;} pages[m-1].push_back({l,f,u,nullptr});return 1;};
 a.add_info=[](void*,KeroMenu m,const char*l,const char*,KeroTextFn f,void*u)->KeroItem{pages[m-1].push_back({l,nullptr,u,f});return 1;};
 a.add_link=[](void*,KeroMenu m,const char*l,const char*,KeroMenu)->KeroItem{pages[m-1].push_back({l,nullptr,nullptr,nullptr});return 1;};
 a.post_job=[](void*,const char*,KeroJobFn f,void*)->int32_t{job=f;return 0;};
 a.notify=[](void*,const char*t){ if(strlen(t)>120){printf("FAIL  note too long: %s\n",t);fails++;} notes.push_back(t);}; a.log=[](void*,int32_t,const char*){};
 auto init=(KeroseneAddonInitFn)GetProcAddress(ad,"kerosene_addon_init"); KeroseneAddonInfoV1 inf{}; ((KeroseneAddonInfoFn)GetProcAddress(ad,"kerosene_addon_info"))(&inf);
 reset(); ck(init(&a)==0&&pages.size()==2&&!strcmp(inf.name,"Mission Skipper"),"loads and builds its pages");
 const std::string before=snap(saves);
 auto find=[&]{notes.clear();press(0,"Find Missions");run();};
 find(); ck(row(0,"Skip: Clear Skies (chapter 1)")&&row(0,"Skip: Buck Me"),"lists the missions on offer"); ck(!row(0,"Skip: Day Release"),"hides a mission not waiting for a result");
 notes.clear(); press(0,"Skip: Clear Skies"); ck(!job&&*passes==0&&note("Press again"),"first press only asks");
 press(0,"Skip: Buck Me"); ck(!job,"a press on another row doesn't confirm the first");
 notes.clear(); press(0,"Skip: Clear Skies");press(0,"Skip: Clear Skies"); run();
 ck(*passes==1&&!isActive(0xEA7EAE22)&&note("Skipped: Clear Skies"),"second press skips, the story moves on"); ck(!strcmp(lastPass,"pass 0xEA7EAE22 0"),"the right mission was passed");
 ck(dirs(bk)==1&&snap(bk/fs::directory_iterator(bk)->path().filename()/"saves")==before,"the backup equals the saves"); ck(snap(saves)==before,"the live saves were not touched");
 ck(strstr(natLog,"FE5BFE97,2")&&strstr(natLog,"D247C0815238CA93(FE5BFE97,3)"),"statistics marks use the right mission name"); ck(!row(0,"Skip: Clear Skies"),"the skipped mission left the list");
 auto attempt=[&](const char* l="Skip: Buck Me"){notes.clear();*passes=0;press(0,l);press(0,l);run();};
 int d=dirs(bk);
 ctl->ticking=0; attempt(); ck(!*passes&&note("A mission is running")&&dirs(bk)==d,"refuses during a mission"); ctl->ticking=1;
 ctl->dead=1; attempt(); ck(!*passes&&note("back on your feet"),"refuses while dead"); ctl->dead=0;
 ctl->loading=1; attempt(); ck(!*passes&&note("loading"),"refuses while loading"); ctl->loading=0;
 ctl->onWait=[]{ sym<Ctl*>("ctl")->ticking=0; }; attempt(); ck(!*passes&&note("A mission is running"),"refuses when a mission starts during the check"); ctl->onWait=nullptr; ctl->ticking=1;
 {HANDLE h=CreateFileW((saves/fs::path("locked.bin")).c_str(),GENERIC_WRITE,0,nullptr,CREATE_ALWAYS,0,nullptr); DWORD w; WriteFile(h,"x",1,&w,nullptr);
  attempt(); ck(!*passes&&note("Not skipped: the backup failed"),"no skip when the backup fails"); CloseHandle(h); fs::remove(saves/"locked.bin");}
 ctl->refuse=1; attempt(); ck(!*passes&&note("The game refused the skip"),"says so when the game refuses"); ctl->refuse=0;
 ctl->fault=1; attempt(); ck(note("WITHOUT saving and restore backup 2"),"a fault names the backup to restore"); ck(!note("Skipped:"),"a fault isn't reported as a skip"); ctl->fault=0;
 ctl->stuck=1; attempt(); ck(*passes==1&&!note("Skipped:")&&note("hasn't moved on"),"a story that doesn't move isn't reported as skipped"); ctl->stuck=0;
 ctl->tryAgain=5; attempt(); ck(*passes==1&&note("Skipped: Buck Me"),"waits for the story's own script");
 sym<void(*)(uint32_t,int)>("addNode")(0x25012A4D,1); find(); ck(row(0,"Skip: Recalibration (chapter 1) - choice 1")&&row(0,"Skip: Recalibration (chapter 1) - choice 2"),"shows each story choice");
 notes.clear();*passes=0;press(0,"Skip: Recal",0);press(0,"Skip: Recal",1); ck(!job,"choice 1 then choice 2 doesn't confirm"); press(0,"Skip: Recal",1);run(); ck(*passes==1&&!strcmp(lastPass,"pass 0x25012A4D 1"),"choice 2 passes code 1");
 sym<void(*)(uint32_t,int)>("addNode")(0x25012A4D,1); find(); ctl->onWait=[]{ sym<Ctl*>("ctl")->onWait=nullptr; press(0,"Skip: Recal",1); press(0,"Skip: Recal",1); };  // choice 2 while choice 1 is being done
 attempt("Skip: Recal"); ck(*passes==1&&!strcmp(lastPass,"pass 0x25012A4D 0")&&note("Still working"),"a press during a skip doesn't change its choice"); ck(!job,"and isn't queued"); ctl->onWait=nullptr;
 find(); ck(note("No mission to skip right now"),"says when there is nothing to skip");
 notes.clear(); press(1,"Show The List");run(); ck(row(1,"Show The List")&&!row(1,"Prologue")&&row(1,"Home Sweet Home"),"lists unfinished self-starting missions"); ck(pages[1].size()<=128,"fits on one page");
 d=dirs(bk); press(1,"Home Sweet Home");press(1,"Home Sweet Home");run(); ck(sym<int(*)()>("armedCount")()==1&&note("will be skipped the moment")&&dirs(bk)==d+1,"sets an automatic skip, with a backup");
 press(1,"Cancel Automatic"); ck(sym<int(*)()>("armedCount")()==0,"cancels it");
 int part=0; for(auto&e:fs::directory_iterator(bk)) part+=e.path().extension()==".partial"; ck(part==0,"no unfinished copies are left behind");
 ck(snap(saves)==before,"the live saves are still byte for byte the same");
 printf("%d failed\n",fails); return fails!=0; }
