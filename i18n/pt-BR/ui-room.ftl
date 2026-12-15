room-line-still-reconnecting = { $count ->
    [one] Reconectando ({ $count }): { $names }
    [many] Reconectando ({ $count }): { $names }
   *[other] Reconectando ({ $count }): { $names }
 }
room-line-moved-to = { $name } moveu a sala para { $at }
room-line-you-moved-to = Você moveu a sala para { $at }
room-state-catching-up = Alcançando
room-member-kind-mac = Mac
room-member-kind-iphone = iPhone
room-member-kind-ipad = iPad
room-member-kind-android-phone = Celular Android
room-member-kind-android-tablet = Tablet Android
room-member-kind-android-tv = Android TV
room-member-kind-linux = Computador Linux
room-member-kind-windows = PC com Windows
room-member-kind-terminal = Computador
room-guest-name = Convidado
room-bar-label = { $show }, assistindo junto com { $names }
room-chat-picked-up = { $name } retomou a sala · Episódio { $episode }
room-chat-you-picked-up = Você retomou a sala · Episódio { $episode }
room-chat-paused-for-reconnecting = Pausado por { $names } · reconectando
room-chat-name-changed = { $old } agora é { $name }
room-chat-you-name-changed = Agora você é { $name }
room-name-title = Seu nome nas salas
room-name-line = Todos na sala veem este nome, e seus links de convite o levam.
room-name-empty = Vazio, os outros veem { $device }.
room-name-count = { $count } / { $max }
room-name-change = Mudar seu nome…
room-name-save = Salvar
room-name-field = Nome
room-name-own-hint = Mudar seu nome
room-name-tv-ok-hint = OK muda seu nome
room-invited-as = Os outros veem você como { $name }
room-invited-as-change = Mudar
room-invited = Você tem um convite
room-chat-seen-as = Os outros na sala veem você como { $name }.
room-chat-set-name = Escolher um nome
