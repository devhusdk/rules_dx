SELECT
    first_table.amount + 1 AS bumped,
    first_table.id
FROM payments AS first_table
INNER JOIN (SELECT id FROM refunds) AS second_table ON second_table.id = first_table.id
ORDER BY first_table.id, second_table.id DESC
