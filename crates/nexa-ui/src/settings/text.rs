// Reference Settings translations from src/i18n/ru.json.
pub(super) fn text(key: &str) -> &'static str {
    match key {
        "appearance" => nexa_util::i18n::text("Внешний вид"),
        "appearanceDescription" => nexa_util::i18n::text("Настройте рабочее пространство."),
        "applicationLogs" => nexa_util::i18n::text("Журналы приложения"),
        "artistDescription" => nexa_util::i18n::text(
            "Использовать автора файла как папку. Сохранённые изменения реорганизуют распределённые файлы при включённой синхронизации.",
        ),
        "artistDirectory" => nexa_util::i18n::text("Папка по автору"),
        "autoScan" => nexa_util::i18n::text("Сканировать при запуске"),
        "autoScanDescription" => {
            nexa_util::i18n::text("Сканировать библиотеку и входящие при каждом запуске Nexa.")
        }
        "autoUpdate" => nexa_util::i18n::text("Проверять при запуске"),
        "autoUpdateDescription" => {
            nexa_util::i18n::text("Проверять обновления при каждом запуске Nexa.")
        }
        "browse" => nexa_util::i18n::text("Обзор"),
        "cache" => nexa_util::i18n::text("Кэш"),
        "cacheClearError" => {
            nexa_util::i18n::text("Не удалось очистить кэш миниатюр. Попробуйте ещё раз.")
        }
        "cacheClearPartial" => {
            nexa_util::i18n::text("Не удалось удалить записи кэша: {count}. Повторите очистку.")
        }
        "cacheCleared" => nexa_util::i18n::text("Кэш миниатюр очищен."),
        "clearingCache" => nexa_util::i18n::text("Очистка…"),
        "cacheDescription" => nexa_util::i18n::text("Управляйте кэшем миниатюр и местом на диске."),
        "cacheLimit" => nexa_util::i18n::text("Использование диска · Лимит 512 МБ"),
        "cacheUsage" => nexa_util::i18n::text("Использование кэша миниатюр"),
        "cacheUsageUnavailable" => {
            nexa_util::i18n::text("Не удалось измерить кэш миниатюр. Повторная попытка…")
        }
        "cancel" => nexa_util::i18n::text("Отмена"),
        "catalogBackup" => nexa_util::i18n::text("Резервная копия каталога"),
        "catalogBackupDescription" => nexa_util::i18n::text(
            "Сохранение всех записей, авторов, произведений, персонажей, тегов, избранного, порядка файлов и пресетов в JSON. Оригиналы, миниатюры и настройки приложения не включаются. Выберите новое имя файла.",
        ),
        "catalogChooseBackup" => nexa_util::i18n::text("Выбрать копию…"),
        "catalogConfirmReplacement" => nexa_util::i18n::text(
            "Я понимаю, что текущий каталог будет полностью заменён этой резервной копией.",
        ),
        "catalogCreateBackup" => nexa_util::i18n::text("Создать копию"),
        "catalogDescription" => nexa_util::i18n::text(
            "Сохраняйте восстанавливаемую копию каталога и независимые читаемые метаданные.",
        ),
        "catalogExport" => nexa_util::i18n::text("Экспорт метаданных"),
        "catalogExportDescription" => nexa_util::i18n::text(
            "Переносимый JSON с именами, персонажами и их произведениями, исходными папками, относительными путями, избранным, порядком файлов и пресетами. Доступен другим инструментам без базы Nexa. Этот экспорт не предназначен для восстановления каталога.",
        ),
        "catalogExported" => nexa_util::i18n::text("Сохранено: {path}"),
        "catalogNativeOnly" => nexa_util::i18n::text(
            "Резервные копии, экспорт и восстановление доступны в настольном приложении.",
        ),
        "catalogOperationError" => nexa_util::i18n::text("Ошибка операции с каталогом: {error}"),
        "catalogPreview" => nexa_util::i18n::text("В копии файлов: {count}"),
        "catalogRestore" => nexa_util::i18n::text("Восстановить каталог"),
        "catalogRestoreDescription" => nexa_util::i18n::text(
            "Замена текущего каталога резервной копией Nexa. Перед заменой автоматически сохраняется страховочная копия. Оригиналы файлов не изменяются.",
        ),
        "catalogRestoreRequirements" => nexa_util::i18n::text(
            "Сначала отключите и сохраните синхронизацию с диском и автоматическое сканирование. Укажите и сохраните исходные активные папки библиотеки и Stage из списка выше. Версия базы должна быть совместима. Восстанавливается весь каталог: более новая разметка будет заменена.",
        ),
        "catalogRestored" => {
            nexa_util::i18n::text("Каталог восстановлен. Страховочная копия: {path}")
        }
        "catalogSection" => nexa_util::i18n::text("Копии"),
        "catalogWorking" => nexa_util::i18n::text("Обработка каталога…"),
        "characterSeparator" => nexa_util::i18n::text("Разделитель персонажей"),
        "checkDescription" => nexa_util::i18n::text("Проверить наличие новой версии вручную."),
        "checkNow" => nexa_util::i18n::text("Проверить сейчас"),
        "chooseDirectoryError" => nexa_util::i18n::text("Не удалось выбрать папку: {error}"),
        "clearCache" => nexa_util::i18n::text("Очистить кэш"),
        "clearDescription" => nexa_util::i18n::text(
            "Удалить миниатюры из кэша. При необходимости они будут созданы заново.",
        ),
        "copyrightDescription" => nexa_util::i18n::text(
            "Использовать первое по алфавиту произведение как папку. Сохранённые изменения реорганизуют распределённые файлы при включённой синхронизации.",
        ),
        "copyrightDirectory" => nexa_util::i18n::text("Папка по произведению"),
        "downloadProgress" => nexa_util::i18n::text("Прогресс загрузки обновления"),
        "gifDescription" => nexa_util::i18n::text(
            "Подпапка для GIF при включённой синхронизации. Оставьте поле пустым, чтобы пропустить этот уровень. Сохранённые изменения реорганизуют распределённые GIF.",
        ),
        "gifFolder" => nexa_util::i18n::text("Название подпапки для GIF"),
        "idle" => nexa_util::i18n::text("Ожидание"),
        "indexing" => nexa_util::i18n::text("Индексация"),
        "indexingDescription" => {
            nexa_util::i18n::text("Сканируйте библиотеку и папку входящих файлов.")
        }
        "installNotice" => nexa_util::i18n::text(
            "Nexa закроется и перезапустится во время установки. Сначала сохраните незавершённые изменения.",
        ),
        "installUpdate" => nexa_util::i18n::text("Установить обновление"),
        "installVersion" => nexa_util::i18n::text("Установить {version}"),
        "language" => nexa_util::i18n::text("Язык"),
        "languageDescription" => {
            nexa_util::i18n::text("Язык интерфейса. Применяется после сохранения изменений.")
        }
        "lastScan" => nexa_util::i18n::text("Последнее сканирование"),
        "library" => nexa_util::i18n::text("Библиотека"),
        "libraryDescription" => {
            nexa_util::i18n::text("Выберите папку для организованной медиабиблиотеки.")
        }
        "libraryPath" => nexa_util::i18n::text("Папка библиотеки"),
        "loadSettingsError" => nexa_util::i18n::text("Не удалось загрузить настройки: {error}"),
        "loadingSettings" => nexa_util::i18n::text("Загрузка настроек…"),
        "logs" => nexa_util::i18n::text("Журналы"),
        "logsDescription" => nexa_util::i18n::text("Откройте журналы приложения."),
        "logsMissing" => nexa_util::i18n::text("Папка журналов не настроена"),
        "notSelected" => nexa_util::i18n::text("Не выбрано"),
        "openLogs" => nexa_util::i18n::text("Открыть журналы"),
        "openLogsError" => nexa_util::i18n::text("Не удалось открыть журналы: {error}"),
        "preview" => nexa_util::i18n::text("Предпросмотр интерфейса"),
        "previewNotice" => {
            nexa_util::i18n::text("Предпросмотр · Изменения не применяются и не сохраняются.")
        }
        "resetDefaults" => nexa_util::i18n::text("Восстановить по умолчанию"),
        "saveChanges" => nexa_util::i18n::text("Сохранить изменения"),
        "saveNotice" => nexa_util::i18n::text(
            "Изменения применяются после сохранения. Сканирование использует сохранённые папки. Синхронизация с диском работает в фоне, если включена.",
        ),
        "saveSettingsError" => nexa_util::i18n::text("Не удалось сохранить настройки: {error}"),
        "saved" => nexa_util::i18n::text("Настройки сохранены."),
        "scanCounts" => {
            nexa_util::i18n::text("Файлов: {scanned} · Обработано: {extracted} · Проблем: {errors}")
        }
        "scanLibrary" => nexa_util::i18n::text("Сканировать библиотеку"),
        "scanStage" => nexa_util::i18n::text("Сканировать входящие"),
        "scanning" => nexa_util::i18n::text("Сканирование"),
        "sections" => nexa_util::i18n::text("Разделы настроек"),
        "separatorDescription" => {
            nexa_util::i18n::text("Разделитель имён персонажей в названиях файлов.")
        }
        "settings" => nexa_util::i18n::text("Настройки"),
        "staging" => nexa_util::i18n::text("Входящие"),
        "stagingDescription" => nexa_util::i18n::text("Выберите папку для входящих медиафайлов."),
        "stagingPath" => nexa_util::i18n::text("Папка входящих файлов"),
        "folders" => nexa_util::i18n::text("Папки"),
        "foldersDescription" => nexa_util::i18n::text("Папки библиотеки и входящих."),
        "data" => nexa_util::i18n::text("Данные"),
        "dataDescription" => nexa_util::i18n::text("Кэш, резервные копии и журналы."),
        "structure" => nexa_util::i18n::text("Структура"),
        "structureDescription" => {
            nexa_util::i18n::text("Настройте организацию библиотеки на диске.")
        }
        "sync" => nexa_util::i18n::text("Синхронизировать структуру с диском"),
        "syncDescription" => nexa_util::i18n::text(
            "При включении распределённые файлы постепенно перемещаются в заданную структуру. При выключении распределение сохраняет метаданные, оставляя файлы на месте; перемещения приостанавливаются после текущей операции.",
        ),
        "systemLanguage" => nexa_util::i18n::text("Системный"),
        "theme" => nexa_util::i18n::text("Тема"),
        "theme-arctic-blue" => nexa_util::i18n::text("Арктический синий"),
        "theme-forest" => nexa_util::i18n::text("Лес"),
        "theme-aurora" => nexa_util::i18n::text("Аврора"),
        "theme-sunset" => nexa_util::i18n::text("Закат"),
        "theme-mist" => nexa_util::i18n::text("Туман"),
        "themeDescription" => {
            nexa_util::i18n::text("Выберите цветовую тему. Применяется после сохранения.")
        }
        "themeName" => nexa_util::i18n::text("Полночный фиолетовый"),
        "desktopOnlyCache" => nexa_util::i18n::text("Только в настольном приложении / 512 МБ"),
        "thumbnailCache" => nexa_util::i18n::text("Кэш миниатюр"),
        "updates" => nexa_util::i18n::text("Обновления"),
        "updatesDescription" => nexa_util::i18n::text("Следите за текущей версией приложения."),
        "version" => nexa_util::i18n::text("Текущая версия"),
        "videoFolder" => nexa_util::i18n::text("Название подпапки для видео"),
        "videoFolderDescription" => nexa_util::i18n::text("Название подпапки для видеофайлов."),
        _ => "",
    }
}
