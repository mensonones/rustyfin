# Rustyfin em OpenWrt e Linux embarcado (experimental)

O pacote `linux-aarch64-musl` (ARM64, ELF estático) pode funcionar em sistemas Linux sem glibc, como OpenWrt. O pacote `linux-armv7` existente usa musl hard-float em ARMv7 de 32 bits. **Não há pacote MIPS, nem garantia de compatibilidade com cada firmware/CPU.** O teste de CI em Linux ARM64 não substitui validação em um roteador real.

## Antes de instalar

- Use um aparelho ARM64 (`uname -m` retorna `aarch64`) ou ARMv7 hard-float compatível. Não substitua o firmware.
- Comece preferencialmente com 512 MiB de RAM ou mais, um disco USB com sistema de arquivos Linux (ex.: ext4) e um roteador secundário. Isso é uma recomendação inicial, não um requisito medido; observe RAM, temperatura, latência e estabilidade do roteamento.
- Confira o pacote, o hash e a attestation conforme [instalação nativa](instalacao-nativa.md). A partir da v0.56.0 o pacote musl ARM64 é separado do ARM64 GNU.
- Instale `ffprobe` compatível via repositório do firmware, se disponível. Sem ele, o catálogo pode ter codecs e durações incompletos. Não é necessário FFmpeg para servir o arquivo original.

## Perfil leve

O exemplo `packaging/embedded/rustyfin.env.example` funciona também em Linux comum: configure as pastas de dados e mídia, exporte as variáveis do exemplo e inicie o binário com uma conta sem privilégios. O perfil limita o pool SQLite a 4 conexões, os workers Tokio a 2, o scan a 1 arquivo por vez, desliga o watcher, o scan periódico (há scan inicial e manual), o AniList e o trickplay, e define 64 MiB como orçamento do cache recriável. Configurações de scan já salvas no banco prevalecem sobre o ambiente: em uma migração ajuste o intervalo no painel para 0.

`RUSTYFIN_DIRECT_PLAY_ONLY=1` impede iniciar FFmpeg, incluindo remux, transcode, preparação, extração/conversão de legendas e criação de miniaturas. Artes originais, caches existentes e legendas externas não convertidas continuam disponíveis. O cliente precisa reproduzir os codecs e o contêiner; um arquivo incompatível pode não tocar. Não é um limite global de RAM ou disco; dados permanentes, caches não sujeitos à cota e metadados ainda podem crescer. Nenhuma dessas mudanças altera os padrões de instalações existentes.

## Serviço procd (manual)

1. Monte a unidade externa em `/mnt/rustyfin` e confirme a montagem (não apenas a existência da pasta): `grep ' /mnt/rustyfin ' /proc/mounts`. Não prossiga se não estiver montada.
2. Crie uma conta/grupo de serviço exclusivos `rustyfin`, com UID não zero, sem login. Se as ferramentas shadow estiverem instaladas via repositório oficial do seu firmware, por exemplo:

   ```sh
   groupadd -r rustyfin
   useradd -r -M -g rustyfin -s /bin/false rustyfin
   id rustyfin
   ```

3. No diretório do pacote extraído, como administrador, copie os arquivos para **a unidade montada**:

   ```sh
   mkdir -p /mnt/rustyfin/bin /mnt/rustyfin/data /mnt/rustyfin/media
   cp rustyfin /mnt/rustyfin/bin/
   chmod 755 /mnt/rustyfin/bin/rustyfin
   chown rustyfin:rustyfin /mnt/rustyfin/data
   chmod 700 /mnt/rustyfin/data
   cp packaging/openwrt/rustyfin.init /etc/init.d/rustyfin
   chmod 755 /etc/init.d/rustyfin
   # Apenas na primeira instalação; preserve a configuração existente.
   umask 077
   test -e /etc/config/rustyfin || cp packaging/openwrt/rustyfin.config /etc/config/rustyfin
   chmod 600 /etc/config/rustyfin
   ```

4. Garanta que a conta tenha acesso de leitura à mídia (incluindo diretórios pais). Gere um ID único na primeira instalação (`tr -d '-' </proc/sys/kernel/random/uuid`). Edite `/etc/config/rustyfin` com esse ID em `server_id` e `enabled '1'`. O host inicial é somente loopback. Para usar um cliente na LAN, configure o IP privado específico do roteador em `host` e uma senha forte em `admin_password`. Não coloque a senha na linha de comando. O serviço não abre o firewall nem altera o roteamento; mantenha a porta inacessível pela WAN. No painel configure também a senha do usuário Jellyfin Admin, que é separada. `media_dirs` aceita caminhos absolutos separados por vírgula, padrão `/mnt/rustyfin/media`. Não use diretórios de sistema como mídia.

5. Inicie e confira:

   ```sh
   /etc/init.d/rustyfin start
   /etc/init.d/rustyfin status
   logread -e rustyfin
   ```

   Acesse `http://IP-LAN:8097/admin` depois de configurar o host e a senha; em loopback, use acesso local. Confira que o painel mostra **Somente Direct Play**. Faça um scan manual quando copiar arquivos novos. Se o teste estiver estável, habilite o início automático com `/etc/init.d/rustyfin enable`. Se a unidade USB ainda não estiver montada durante o boot, o serviço recusa iniciar: monte-a e inicie manualmente.

6. Pare com `/etc/init.d/rustyfin stop` antes de desmontar; desabilite com `/etc/init.d/rustyfin disable`. Para atualizar o binário, pare primeiro, preserve o diretório de dados e faça [backup offline](configuracao.md). Não remova arquivos de configuração ou a mídia para desinstalar o serviço.

## Proteção adicional contra desconexão do disco

A partir da v0.57.0, configure `option require_marker '1'` em `/etc/config/rustyfin` **depois** de criar `.rustyfin-media` dentro de cada raiz de mídia realmente montada (ex.: `touch /mnt/rustyfin/media/.rustyfin-media`). Reinicie o serviço. A opção não vem ligada para evitar bloquear instalações existentes sem marcador. Veja detalhes, aviso no painel e limites em [proteção de mídia removível](configuracao.md#proteção-de-mídia-removível-e-de-rede).

## Validação pendente

CI: o build ARM64 musl verifica arquitetura e ausência de loader/bibliotecas dinâmicas, inicia o servidor, analisa mídia de teste via FFprobe simulado, negocia Direct Play, confirma HTTP 206/Range e verifica que FFmpeg nunca é invocado. O serviço procd é testado com funções simuladas. Ainda é necessário validar boot, montagem USB, consumo real, reprodução prolongada e impacto no roteamento em OpenWrt físico.
