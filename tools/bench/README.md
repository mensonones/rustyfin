# Comparativo de desempenho (Rustyfin × Jellyfin)

`bench.py` roda os dois servidores em containers Docker com os mesmos limites de CPU e memória, um de cada vez, na
mesma biblioteca (montada somente leitura), e mede pegada de recursos, varredura (inclusive em escala), API, Direct
Play, transcodificação HLS e estabilidade. `report.py` transforma os JSON em tabelas Markdown. Os resultados e a
interpretação estão em [docs/desempenho.md](../../docs/desempenho.md).

Requisitos: Python 3.8+, Docker, a imagem do Rustyfin e `jellyfin/jellyfin:latest`. Só usa a biblioteca padrão.

```bash
# Fixe a versão a medir: a imagem :latest muda a cada build
git archive v0.16.0 | docker build -t rustyfin-bench:v0.16.0 -

python tools/bench/bench.py --profile folgado --rustyfin-image rustyfin-bench:v0.16.0 \
    --media /caminho/da/biblioteca --scale 1000,3000 --soak-min 5 --out tools/bench/results/folgado.json
python tools/bench/bench.py --profile restrito --rustyfin-image rustyfin-bench:v0.16.0 \
    --media /caminho/da/biblioteca --scenarios CDE --scale "" --transcode-sessions 1 --reps 3 --soak-min 0 \
    --out tools/bench/results/restrito.json

# Cada etapa é gravada em --out assim que termina. Se a execução cair ou for interrompida, retome com --resume
# (repete só o que falta: cenários C a F e a escala que ainda não foram medidos sem erro).

python tools/bench/report.py tools/bench/results/folgado.json tools/bench/results/restrito.json
```

`--media` deve ter as pastas `filmes/` e `series/`. Perfis: `folgado` (4 CPUs, 4 GB) e `restrito` (1 CPU, 512 MB).
Cenários (`--scenarios`): **A** pegada, **B** biblioteca e escala, **C** API, **D** Direct Play, **E** transcodificação,
**F** estabilidade (a pegada e a varredura inicial sempre rodam).

## Cuidados para uma medição válida

- Rode com a máquina quieta: outras compilações, builds do Docker e sessões de trabalho no mesmo repositório distorcem os números.
- Fixe a imagem (`--rustyfin-image`), senão um build no meio da rodada troca a versão medida.
- O harness aquece o cache de arquivos dentro da VM do Docker; em Windows com WSL2, a primeira leitura de um disco montado é muito lenta.
- Uma rodada completa leva cerca de uma hora e meia.

## Benchmark nativo e estabilidade (v0.59.0+)

`native.py` usa uma instância independente em loopback, porta efêmera, SQLite e cache temporários,
sem Docker, bibliotecas pessoais ou credenciais existentes. Requer Python 3.8+, Linux/Unix,
FFmpeg com libx264/AAC e FFprobe. Gere o binário que deseja medir:

```bash
cargo build --release --locked
# Rodada curta (60 s de carga, além de inicialização/repouso/recuperação).
python3 tools/bench/native.py --binary target/release/rustyfin --out native-short.json

# 8 h de carga; para 24 h, use 86400 segundos e outro nome de relatório.
python3 tools/bench/native.py --binary target/release/rustyfin \
  --duration-seconds 28800 --out native-8h.json

# Perfil embarcado: sem remux/transcode, com 2 workers Tokio, 4 conexões SQLite e 1 probe.
python3 tools/bench/native.py --binary target/release/rustyfin --direct-play-only \
  --duration-seconds 28800 --out embedded-8h.json
```

O FFmpeg local gera um clipe sintético de 12 s (H.264/AAC silencioso, 320×180); no perfil
embarcado o servidor não o usa durante a carga. Cada ciclo confere o status 206, os headers
e os bytes de uma faixa variável. No perfil software, a cada 15 ciclos (configurável com
`--media-every`), baixa o primeiro segmento do remux HLS e do transcode HLS, envia
`Stopped`, verifica se as sessões foram liberadas e consome um stream progressivo completo.
`--period-seconds`, `--sample-seconds` e `--idle-seconds` controlam a cadência e as fases.
Os últimos dois devem respeitar o intervalo de amostragem.

O JSON inclui SHA-256 do binário e da fixture, perfil, versão FFmpeg, duração, ciclos,
tempos de início/scan, latência (ms), RSS, CPU do processo (exclui FFmpeg), disco/cache,
contagem de eventos de diagnóstico e encerramento gracioso. Cada métrica tem contagem,
primeiro/último, mínimo/máximo, média de todas as amostras e p50/p95 das últimas 2.048;
valores indisponíveis ficam como `null`. CPU/cache podem reaproveitar amostras do servidor.
Não há limites universais de latência ou RAM nem falha automática por avisos de diagnóstico.
O teste falha em erros de protocolo, conteúdo, liberação de sessões, diagnóstico ou saída
do servidor. Checkpoints são atômicos; use um novo arquivo por execução.

A CI faz uma rodada curta nos dois perfis e publica os JSON como artefato, inclusive em falha.
Rodadas longas repetem operações sintéticas; não equivalem a assistir vídeo por 8/24 h em
tempo real, nem validam Wi-Fi, bateria, tela apagada, hardware encoder ou grandes bibliotecas.
A execução nativa no hardware desejado e sua comparação ficam a cargo de cada medição.
