WITH recent AS (
 SELECT *, row_number() OVER (PARTITION BY id ORDER BY day DESC) AS position,
 lag(version) OVER (PARTITION BY id ORDER BY day) AS previous
 FROM reports WHERE day > date('now','-30 days')
), first_seen AS (
 SELECT id, min(day) AS first FROM reports GROUP BY id
), counts AS (
SELECT 'day' AS metric, day AS label, count(*) AS n FROM recent GROUP BY day
UNION ALL SELECT 'version', version, count(*) FROM recent WHERE position=1 GROUP BY version
UNION ALL SELECT 'total','Activas · 30 días',count(*) FROM recent WHERE position=1
UNION ALL SELECT 'total','Activas hoy · UTC',count(*) FROM recent WHERE day=date('now')
UNION ALL SELECT 'total','Cambiaron de versión',count(DISTINCT id) FROM recent WHERE previous <> version
), features AS (
SELECT 'total','Primera señal · 30 días',count(*) FROM first_seen WHERE first>date('now','-30 days')
UNION ALL SELECT 'feature','Barra',sum(taskbar) FROM recent WHERE position=1
UNION ALL SELECT 'feature','Widgets',sum(widgets) FROM recent WHERE position=1
UNION ALL SELECT 'feature','Diálogos',sum(dialogs) FROM recent WHERE position=1
), details AS (
SELECT 'extra' AS metric,'Windows 11 o posterior · % de muestras' AS label,round(avg(win11)*100,1) AS n FROM recent
UNION ALL SELECT 'extra','CPU media · % de un núcleo',round(avg(cpu)/10,2) FROM recent
UNION ALL SELECT 'extra','Memoria privada media · MiB',round(avg(ram),1) FROM recent
UNION ALL SELECT 'extra','Informes con fallo',sum(crash) FROM recent
UNION ALL SELECT 'extra','Informes de estabilidad',count(crash) FROM recent
), retention AS (
SELECT 'extra','Retorno día 7 · %',round(100.0*avg(EXISTS(SELECT 1 FROM reports r WHERE r.id=f.id AND r.day=date(f.first,'+7 days'))),1)
 FROM first_seen f WHERE first BETWEEN date('now','-59 days') AND date('now','-8 days')
UNION ALL SELECT 'extra','Retorno día 30 · %',round(100.0*avg(EXISTS(SELECT 1 FROM reports r WHERE r.id=f.id AND r.day=date(f.first,'+30 days'))),1)
 FROM first_seen f WHERE first BETWEEN date('now','-59 days') AND date('now','-31 days')
) SELECT * FROM counts UNION ALL SELECT * FROM features UNION ALL SELECT * FROM details UNION ALL SELECT * FROM retention;
