room-line-still-reconnecting = { $count ->
    [one] Переподключение ({ $count }): { $names }
    [few] Переподключение ({ $count }): { $names }
    [many] Переподключение ({ $count }): { $names }
   *[other] Переподключение ({ $count }): { $names }
 }
room-line-moved-to = { $name }: комната перемотана на { $at }
room-line-you-moved-to = Вы перемотали комнату на { $at }
room-state-catching-up = Догоняет
room-member-kind-mac = Mac
room-member-kind-iphone = iPhone
room-member-kind-ipad = iPad
room-member-kind-android-phone = Android-смартфон
room-member-kind-android-tablet = Android-планшет
room-member-kind-android-tv = Android TV
room-member-kind-linux = Компьютер с Linux
room-member-kind-windows = ПК с Windows
room-member-kind-terminal = Компьютер
room-guest-name = Гость
room-bar-label = { $show }, вы смотрите вместе с { $names }
room-chat-picked-up = { $name }: комната снова открыта · Эпизод { $episode }
room-chat-you-picked-up = Вы снова открыли комнату · Эпизод { $episode }
room-chat-paused-for-reconnecting = Пауза: ждём { $names } · переподключение
room-chat-name-changed = { $old } теперь { $name }
room-chat-you-name-changed = Теперь вы { $name }
room-name-title = Ваше имя в комнатах
room-name-line = Все в комнате видят это имя, и ваши ссылки-приглашения его передают.
room-name-empty = Если оставить пустым, другие видят { $device }.
room-name-count = { $count } / { $max }
room-name-change = Сменить имя…
room-name-save = Сохранить
room-name-field = Имя
room-name-own-hint = Сменить имя
room-name-tv-ok-hint = OK: сменить имя
room-invited-as = Другие видят вас как { $name }
room-invited-as-change = Изменить
room-invited = Вас пригласили
room-chat-seen-as = Другие в комнате видят вас как { $name }.
room-chat-set-name = Указать имя
