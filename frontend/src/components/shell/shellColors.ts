export const SHELL_COLOR_INIT_CMD = [
  " export COLORTERM=truecolor CLICOLOR=1 LS_COLORS='di=1;36:ln=1;35:so=1;32:pi=33:ex=1;32:bd=1;33:cd=1;33:*.tar=1;31:*.tgz=1;31:*.gz=1;31:*.zip=1;31:*.xz=1;31:*.bz2=1;31:*.log=33:*.conf=36:*.ini=36:*.yml=36:*.yaml=36:*.json=36:*.sh=1;32';",
  " alias ls='ls --color=auto' ll='ls -alFh --color=auto' la='ls -AF --color=auto' grep='grep --color=auto' egrep='egrep --color=auto' fgrep='fgrep --color=auto' diff='diff --color=auto' 2>/dev/null;",
  ' if [ -n "$BASH_VERSION" ]; then PROMPT_COMMAND="";',
  ' if [ "$(id -u)" = "0" ]; then PS1=\'\\[\\e[38;2;23;147;209m\\]╭─[\\[\\e[1;31m\\]\\u\\[\\e[0m\\]@\\[\\e[1;38;2;23;147;209m\\]\\h\\[\\e[38;2;23;147;209m\\]]─[\\[\\e[1;36m\\]\\w\\[\\e[38;2;23;147;209m\\]]\\n╰─\\[\\e[1;31m\\]#\\[\\e[0m\\] \';',
  ' else PS1=\'\\[\\e[38;2;23;147;209m\\]╭─[\\[\\e[1;38;2;56;189;248m\\]\\u\\[\\e[0m\\]@\\[\\e[1;38;2;23;147;209m\\]\\h\\[\\e[38;2;23;147;209m\\]]─[\\[\\e[1;33m\\]\\w\\[\\e[38;2;23;147;209m\\]]\\n╰─\\[\\e[1;38;2;23;147;209m\\]$\\[\\e[0m\\] \'; fi;',
  ' elif [ -n "$ZSH_VERSION" ]; then',
  ' if [ "$(id -u)" = "0" ]; then PROMPT=\'%F{32}╭─[%B%F{196}%n%f%b@%B%F{32}%m%f%b%F{32}]─[%B%F{51}%~%f%b%F{32}]%f\'$\'\\n\'"%F{32}╰─%B%F{196}#%f%b ";',
  ' else PROMPT=\'%F{32}╭─[%B%F{39}%n%f%b@%B%F{32}%m%f%b%F{32}]─[%B%F{220}%~%f%b%F{32}]%f\'$\'\\n\'"%F{32}╰─%B%F{39}$%f%b "; fi; fi;',
  " clear; printf '\\033[1;38;2;23;147;209m   /\\\\\\033[0m     \\033[1;36m%s@%s\\033[0m\\n\\033[1;38;2;23;147;209m  /  \\\\\\033[0m    \\033[90mKernel:\\033[0m %s\\n\\033[1;38;2;23;147;209m /\\\\   \\\\\\033[0m   \\033[90mUptime:\\033[0m %s\\n\\n' \"$(whoami)\" \"$(hostname)\" \"$(uname -sr)\" \"$(uptime -p 2>/dev/null || uptime | sed 's/.*up //;s/,.*//')\"\n",
].join('')
