SELECT a
FROM t;

WITH final AS (
    SELECT
        foo.a,
        foo.b
    FROM foo
)

SELECT * FROM final
ORDER BY a;

WITH final AS (
    SELECT
        foo.a,
        foo.b
    FROM foo
)

SELECT COUNT(*) AS n FROM final;
