FROM elementsproject/lightningd:v26.06.10

EXPOSE 9735 9736 9835

COPY entrypoint.sh /usr/local/bin/ember-entrypoint.sh
RUN chmod +x /usr/local/bin/ember-entrypoint.sh

ENTRYPOINT ["/usr/local/bin/ember-entrypoint.sh"]
