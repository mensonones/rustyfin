import pathlib, subprocess, tempfile
def run(*args):
    return subprocess.run(['ffmpeg','-nostdin','-hide_banner','-loglevel','error','-y',*map(str,args)],check=True,capture_output=True).stdout
def escaped(path):
    def level(v, specials):
        return ''.join(('\\' if c in specials or c.isspace() else '')+c for c in v)
    return level(level(str(path), "\\':"), "\\'[],;")
with tempfile.TemporaryDirectory() as d:
    root=pathlib.Path(d); ass=root/'style.ass'; srt=root/'basic.srt'
    ass.write_text('''[Script Info]
ScriptType: v4.00+
PlayResX: 320
PlayResY: 180
[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,DejaVu Sans,36,&H0000FFFF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:07.00,0:00:09.00,Default,,0,0,0,,{\\pos(160,90)}TESTE ASS
''')
    srt.write_text('1\n00:00:07,000 --> 00:00:09,000\nOutra faixa\n')
    video=root/"filme : [x],;' espaço.mkv"
    run('-f','lavfi','-i','color=black:s=320x180:r=10:d=12','-i',srt,'-i',ass,'-map','0:v','-map','1:s','-map','2:s','-c:v','libx264','-c:s','copy',video)
    name=escaped(video)
    graph=f"[0:V:0]setpts=PTS+6.000/TB,subtitles=filename={name}:si=1,setpts=PTS-6.000/TB[v]"
    out=run('-ss','6','-i',video,'-filter_complex',graph,'-map','[v]','-ss','1.5','-frames:v','1','-pix_fmt','rgb24','-f','rawvideo','pipe:1')
    plain=run('-ss','6','-i',video,'-map','0:v','-ss','1.5','-frames:v','1','-pix_fmt','rgb24','-f','rawvideo','pipe:1')
    assert len(out)==len(plain)==320*180*3
    yellow=sum(1 for i in range(0,len(out),3) if out[i]>140 and out[i+1]>140 and out[i+2]<100)
    print('pixels amarelos no seek: ',yellow)
    assert yellow>30 and out!=plain
    print('PASS: libass, segunda faixa, estilo, seek e caminho com pontuação')
