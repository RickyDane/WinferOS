// bench N OUT -- cmd args.. -- cmd args.. : runs the commands in turns, N times each; prints the median and the 10th percentile in ms
#define _GNU_SOURCE
#include <fcntl.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>
extern char **environ;
static double now(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return t.tv_sec*1e3+t.tv_nsec/1e6;}
static int cmp(const void*a,const void*b){double x=*(double*)a,y=*(double*)b;return (x>y)-(x<y);}
int main(int c,char**v){
  int n=atoi(v[1]),k=0;char*out=v[2],**cmd[32];
  for(int i=3;i<c;i++) if(!strcmp(v[i],"--")){v[i]=0;cmd[k++]=v+i+1;}
  double*t=malloc(sizeof(double)*n*k);
  char*in=getenv("IN");
  for(int r=-3;r<n;r++) for(int j=0;j<k;j++){
    int i=(j+r+3)%k; int o=open(out,O_WRONLY|O_CREAT|O_TRUNC,0600), f=open(in?in:"/dev/null",O_RDONLY);
    posix_spawn_file_actions_t a;posix_spawn_file_actions_init(&a);posix_spawn_file_actions_adddup2(&a,f,0);posix_spawn_file_actions_adddup2(&a,o,1);
    posix_spawn_file_actions_addopen(&a,2,"/dev/null",O_WRONLY,0);
    double s=now();pid_t p;int st;if(posix_spawnp(&p,cmd[i][0],&a,0,cmd[i],environ)){perror(cmd[i][0]);return 1;}waitpid(p,&st,0);
    if(r>=0)t[i*n+r]=now()-s;close(o);close(f);posix_spawn_file_actions_destroy(&a);}
  for(int i=0;i<k;i++){qsort(t+i*n,n,sizeof(double),cmp);printf("%.3f\t%.3f\t%s\n",t[i*n+n/2],t[i*n+n/10],cmd[i][0]);}
}
