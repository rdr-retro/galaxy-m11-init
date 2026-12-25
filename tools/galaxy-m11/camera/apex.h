#include <fcntl.h>
#include <errno.h>
#include <sys/mount.h>
#include <sys/ioctl.h>
#include <linux/loop.h>
#include <sys/mman.h>
static int apex(const char*file,const char*name){
 char dst[200]; snprintf(dst,200,"/apex/%s",name); mkdir("/apex",0755); mkdir(dst,0755);
 char pr[240]; snprintf(pr,240,"%s/apex_manifest.pb",dst); if(!access(pr,0))return 0;
 int fd=open(file,O_RDONLY|O_CLOEXEC); if(fd<0){perror(file);return 1;}
 off64_t off=0; unsigned char h[30]; char n[256]; long pos=0,data=-1; 
 off64_t end=lseek64(fd,0,SEEK_END); int tl=66000; if(tl>end)tl=end; unsigned char*t=malloc(tl); pread64(fd,t,tl,end-tl);
 int e=tl-22; while(e>=0&&memcmp(t+e,"PK\5\6",4))e--; if(e<0){printf("apex sin fin\n");return 1;}
 uint32_t cs=*(uint32_t*)(t+e+12),co=*(uint32_t*)(t+e+16); unsigned char*d=malloc(cs); pread64(fd,d,cs,co);
 for(uint32_t p=0;p+46<=cs&&!memcmp(d+p,"PK\1\2",4);){int nl=*(uint16_t*)(d+p+28);if(nl==16&&!memcmp(d+p+46,"apex_payload.img",16)){uint32_t lo=*(uint32_t*)(d+p+42);pread64(fd,h,30,lo);data=lo+30+*(uint16_t*)(h+26)+*(uint16_t*)(h+28);if(0)printf("%s: imagen en %ld metodo %d\n",name,data,*(uint16_t*)(d+p+10));}p+=46+nl+*(uint16_t*)(d+p+30)+*(uint16_t*)(d+p+32);}
 if(data<0)return 1;
 for(int i=0;i<16;i++){char ld[40],sy[60],b[40]="";snprintf(sy,60,"/sys/block/loop%d/dev",i);int s=open(sy,O_RDONLY);if(s<0)continue;read(s,b,39);close(s);int a,c;sscanf(b,"%d:%d",&a,&c);snprintf(ld,40,"/dev/loop%d",i);mknod(ld,S_IFBLK|0600,makedev(a,c));int l=open(ld,O_RDONLY|O_CLOEXEC);if(l<0)continue;struct loop_info64 li;if(!ioctl(l,LOOP_GET_STATUS64,&li)){close(l);continue;}
  if(ioctl(l,LOOP_SET_FD,fd)){perror("LOOP_SET_FD");close(l);continue;} memset(&li,0,sizeof li);li.lo_offset=data;li.lo_flags=LO_FLAGS_READ_ONLY|LO_FLAGS_AUTOCLEAR; if(ioctl(l,LOOP_SET_STATUS64,&li))perror("LOOP_SET_STATUS64");
  int r=mount(ld,dst,"ext4",MS_RDONLY|MS_NODEV|MS_NOSUID|MS_NOATIME,"noload"); if(r)fprintf(stderr,"montar %s: %s\n",dst,strerror(errno)); close(l); close(fd); return r;}
 printf("sin loop\n"); return 1;}
